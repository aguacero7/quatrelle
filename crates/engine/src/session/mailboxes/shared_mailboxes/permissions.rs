// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! A folder's permissions on an Exchange server (EWS), for one of the account's own folders: read
//! each time the window opens, never kept; written as a whole only with `confirm`, after the
//! summary of what changes (`folder.setPermissions` without it writes nothing and gives the
//! summary); then read again, and what the server didn't do as asked said ([`PermissionGap`]).
//!
//! What's written is the set read, with the user's changes alone: an entry not touched goes back
//! as it came, Default and Anonymous are never changed by being left out, nobody can be added but
//! by an address, and a set that can't go back whole (cut, someone twice, someone with nothing to
//! name them by, a right read as a value Quatrelle doesn't know) isn't written. Sharing a calendar
//! or contacts is the same write for one person, and a notice opened as a draft for them once the
//! server says they have what was given: nothing is sent.

use std::sync::atomic::{AtomicU64, Ordering};

use quatrelle_model::job::{
    Level, MAX_PERMISSIONS, PERMISSION_NAME_CHARS, PERMISSIONS_CHANGED, Permission, PermissionFolder, PermissionGap, PermissionSet, Rights, Who,
    everyone_widened, permission_changes, permission_gaps,
};

use super::*;

/// Numbers the readings, so a late answer to an earlier window is told from the current one's.
static ASKED: AtomicU64 = AtomicU64::new(1);

/// The longest subject and text of a share's notice.
const NOTICE_SUBJECT: usize = 255;
const NOTICE_BODY: usize = 10_000;

/// Why a folder's permissions can't be read here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionsRefusal {
    NoAccount,
    /// Not an Exchange account (IMAP, JMAP, POP, a local one).
    NotExchange,
    /// Microsoft 365 (Graph): not read by Quatrelle yet.
    Graph,
    /// Not one of the account's own mailbox's folders: a shared mailbox's, a public folder, the
    /// online archive's, a colleague's calendar, one subscribed to by its link.
    NotOwn,
    /// Kept on this computer only.
    Local,
    NoFolder,
    /// Working offline, or the account isn't connected: the server has to be asked.
    Offline,
}

impl PermissionsRefusal {
    /// Why, in Quatrelle's words (a key of the interface's catalogs).
    pub fn reason(self) -> &'static str {
        match self {
            PermissionsRefusal::NoAccount => "no such account",
            PermissionsRefusal::NotExchange => "only an Exchange server keeps permissions on folders",
            PermissionsRefusal::Graph => "Microsoft 365's folder permissions aren't read by Quatrelle yet",
            PermissionsRefusal::NotOwn => "only the folders of the account's own mailbox: not someone else's, a public folder or the online archive",
            PermissionsRefusal::Local => "this one is kept on this computer only: nobody else sees it",
            PermissionsRefusal::NoFolder => "no such folder",
            PermissionsRefusal::Offline => "connect first: the server keeps these permissions",
        }
    }
}

/// A share waiting for the server to say the person has what was given: then the notice is
/// opened as a draft to them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareNotice {
    pub email: String,
    pub level: Level,
    pub subject: String,
    pub body: String,
}

/// The window on a folder's permissions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermissionsView {
    pub account: String,
    pub folder: PermissionFolder,
    /// The folder's name, as the account lists it.
    pub name: String,
    pub ask: u64,
    /// What the server listed last; `None` while reading, or when what it has isn't known (a
    /// write whose read back failed).
    pub read: Option<PermissionSet>,
    pub loading: bool,
    pub writing: bool,
    pub error: Option<String>,
    /// The set last written, and where what came back isn't it (empty: as asked).
    pub asked: Option<Vec<Permission>>,
    pub gaps: Option<Vec<PermissionGap>>,
    /// Counts the server's answers: the window takes its set again at each.
    pub revision: u64,
    pub share: Option<ShareNotice>,
    /// The notice opened for a share (its compose id), once the server confirmed it.
    pub notice_opened: Option<u64>,
}

/// A single address, lowercased; `None` for anything else.
fn one_address(text: &str) -> Option<String> {
    let email = text.trim().to_ascii_lowercase();
    let ok = quatrelle_model::addr::parse_list(&email).is_ok_and(|l| l.len() == 1 && l.first().is_some_and(|a| a.email.eq_ignore_ascii_case(&email)));
    (ok && !email.contains(['/', '\\'])).then_some(email)
}

/// An entry as a command gives it: whom (`{"kind": "user", "address"}`, `default`, `anonymous`,
/// or someone read, by any of their ids), and a named level or the rights right by right.
fn entry_of(v: &serde_json::Value, calendar: bool) -> Result<Permission, CmdError> {
    let who: Who = serde_json::from_value(v.get("who").cloned().unwrap_or_default()).map_err(|_| CmdError::Params("an entry names nobody".into()))?;
    let rights = match (v.get("rights"), v.get("level").and_then(|l| l.as_str())) {
        (Some(r), _) if !r.is_null() => {
            serde_json::from_value::<Rights>(r.clone()).map_err(|_| CmdError::Params("rights that aren't rights".into()))?
        }
        (_, Some(name)) => {
            let level = Level::from_name(name).ok_or_else(|| CmdError::Params(format!("not a level: {name}")))?;
            if !Level::named(calendar).contains(&level) {
                return Err(CmdError::Params(format!("not a level of this folder: {name}")));
            }
            level.rights().unwrap_or_default()
        }
        _ => return Err(CmdError::Params("an entry needs a level or its rights".into())),
    };
    if !calendar && rights.read.calendar_only() {
        return Err(CmdError::Params("only a calendar is read by its availability".into()));
    }
    Ok(Permission { who, rights, said: None, unreadable: false })
}

impl Session {
    /// The folder `kind` and `id` name: a mail folder by its path, a calendar, address book or
    /// task list by its id (a task list's empty for the account's Tasks).
    pub fn permission_folder(kind: &str, id: &str) -> Result<PermissionFolder, CmdError> {
        Ok(match kind {
            "mail" => PermissionFolder::Mail { path: id.to_string() },
            "calendar" => PermissionFolder::Calendar { id: id.to_string() },
            "contacts" => PermissionFolder::Contacts { id: id.to_string() },
            "tasks" => PermissionFolder::Tasks { id: id.to_string() },
            other => return Err(CmdError::Params(format!("not a kind of folder: {other}"))),
        })
    }

    /// Why `folder`'s permissions can't be read for `account`, or `None` when they can: one of
    /// the account's own mailbox's folders, on an Exchange server, connected.
    pub fn permissions_refused(&self, account: &str, folder: &PermissionFolder) -> Option<PermissionsRefusal> {
        let Some(a) = self.account(account) else { return Some(PermissionsRefusal::NoAccount) };
        if a.config.graph.is_some() {
            return Some(PermissionsRefusal::Graph);
        }
        if a.config.ews.is_none() || a.is_local() {
            return Some(PermissionsRefusal::NotExchange);
        }
        let p = self.pim.get(account);
        let own = match folder {
            PermissionFolder::Mail { path } => match a.folders.iter().find(|f| f.path == *path) {
                None => return Some(PermissionsRefusal::NoFolder),
                Some(f) => f.mailbox.is_none() && !f.archive && !quatrelle_model::is_public_folder(&f.path) && f.selectable,
            },
            PermissionFolder::Calendar { id } => match p.and_then(|p| p.calendars.iter().find(|c| c.id == *id)) {
                None => return Some(PermissionsRefusal::NoFolder),
                Some(_) if id == quatrelle_model::pim::LOCAL => return Some(PermissionsRefusal::Local),
                Some(c) => !c.not_own && (id == "ews:calendar" || id.strip_prefix("ews:folder:").is_some_and(|x| !x.is_empty())),
            },
            PermissionFolder::Contacts { id } => match p.and_then(|p| p.books.iter().find(|b| b.id == *id)) {
                None => return Some(PermissionsRefusal::NoFolder),
                Some(_) if id == quatrelle_model::pim::LOCAL || quatrelle_model::pim::is_local_book(id) => return Some(PermissionsRefusal::Local),
                Some(b) => !b.read_only && (id == "ews:contacts" || id.strip_prefix("ews:book:").is_some_and(|x| !x.is_empty())),
            },
            PermissionFolder::Tasks { id } if id.is_empty() => true,
            PermissionFolder::Tasks { id } => match p.and_then(|p| p.task_lists.iter().find(|l| l.id == *id)) {
                None => return Some(PermissionsRefusal::NoFolder),
                Some(_) if quatrelle_model::pim::is_local_task_list(id) => return Some(PermissionsRefusal::Local),
                Some(_) => id.strip_prefix("ews:tasks:").is_some_and(|x| !x.is_empty()),
            },
        };
        if !own {
            return Some(PermissionsRefusal::NotOwn);
        }
        if self.prefs.work_offline || !a.status.is_online() {
            return Some(PermissionsRefusal::Offline);
        }
        None
    }

    /// The name `folder` has in `account`.
    fn permission_folder_name(&self, account: &str, folder: &PermissionFolder) -> String {
        let p = self.pim.get(account);
        let name = match folder {
            PermissionFolder::Mail { path } => self
                .account(account)
                .and_then(|a| a.folders.iter().find(|f| f.path == *path))
                .map(|f| f.name.clone().unwrap_or_else(|| quatrelle_model::utf7::decode(f.path.rsplit(['/', '.']).next().unwrap_or(&f.path)))),
            PermissionFolder::Calendar { id } => p.and_then(|p| p.calendars.iter().find(|c| c.id == *id)).map(|c| c.name.clone()),
            PermissionFolder::Contacts { id } => p.and_then(|p| p.books.iter().find(|b| b.id == *id)).map(|b| b.name.clone()),
            PermissionFolder::Tasks { id } if id.is_empty() => Some("Tasks".into()),
            PermissionFolder::Tasks { id } => p.and_then(|p| p.task_lists.iter().find(|l| l.id == *id)).map(|l| l.name.clone()),
        };
        name.unwrap_or_default()
    }

    /// Open the window on `folder`'s permissions and ask the server for them.
    pub fn folder_permissions(&mut self, account: &str, folder: PermissionFolder) -> CmdResult {
        if let Some(why) = self.permissions_refused(account, &folder) {
            return Err(CmdError::Disabled(why.reason().into()));
        }
        let ask = ASKED.fetch_add(1, Ordering::Relaxed);
        let name = self.permission_folder_name(account, &folder);
        self.permissions = Some(PermissionsView {
            account: account.to_string(),
            folder: folder.clone(),
            name: name.clone(),
            ask,
            read: None,
            loading: true,
            writing: false,
            error: None,
            asked: None,
            gaps: None,
            revision: 0,
            share: None,
            notice_opened: None,
        });
        self.jobs.push(Job::FolderPermissions { account: account.to_string(), ask, folder: folder.clone(), set: None, seen: None });
        Ok(serde_json::json!({"account": account, "kind": folder.kind(), "name": name}))
    }

    /// Read the folder's permissions again (after a failure, or to see what changed meanwhile).
    pub fn reread_permissions(&mut self) -> CmdResult {
        let v = self.permissions.as_mut().ok_or_else(|| CmdError::Disabled("the permissions aren't open".into()))?;
        if v.loading || v.writing {
            return Ok(serde_json::json!({"asked": false}));
        }
        v.loading = true;
        v.error = None;
        let (account, ask, folder) = (v.account.clone(), v.ask, v.folder.clone());
        self.jobs.push(Job::FolderPermissions { account, ask, folder, set: None, seen: None });
        Ok(serde_json::json!({"asked": true}))
    }

    pub fn close_permissions(&mut self) -> CmdResult {
        self.permissions = None;
        Ok(serde_json::json!({}))
    }

    /// The set to write in place of what was read, from `wanted` as a command gives it, checked:
    /// the people read keep their ids, those added are addresses, Default and Anonymous left out
    /// go back as read, and nothing that can't go back whole.
    fn permissions_to_write(&self, wanted: Vec<Permission>) -> Result<(PermissionsView, PermissionSet, Vec<Permission>), CmdError> {
        let v = self.permissions.clone().ok_or_else(|| CmdError::Disabled("open the folder's permissions first".into()))?;
        if v.loading || v.writing {
            return Err(CmdError::Disabled("wait for the server's answer".into()));
        }
        let read = v.read.clone().ok_or_else(|| CmdError::Disabled("the server's permissions aren't known: read them again".into()))?;
        if let Some(why) = read.unwritable() {
            return Err(CmdError::Disabled(why.into()));
        }
        if wanted.len() > MAX_PERMISSIONS {
            return Err(CmdError::Params(format!("at most {MAX_PERMISSIONS} people")));
        }
        let own = self.account(&v.account).map(|a| a.config.email.to_ascii_lowercase()).unwrap_or_default();
        let mut out: Vec<Permission> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for mut w in wanted {
            match read.get(&w.who) {
                Some(r) => {
                    if r.unreadable && r.rights == w.rights {
                        return Err(CmdError::Disabled(format!(
                            "{} has rights the server gave oddly: choose their level again first",
                            r.who.shown()
                        )));
                    }
                    w.who = r.who.clone();
                }
                None => {
                    let Who::User { address, name, sid } = &w.who else {
                        return Err(CmdError::Params("only a person can be added, by their address".into()));
                    };
                    let address = one_address(address).ok_or_else(|| CmdError::Params(format!("not an email address: {address}")))?;
                    if !sid.is_empty() {
                        return Err(CmdError::Params("someone is added by their address".into()));
                    }
                    if address == own {
                        return Err(CmdError::Params("that's this account itself: it has every right".into()));
                    }
                    let name: String = name.chars().filter(|c| !c.is_control()).take(PERMISSION_NAME_CHARS).collect();
                    w.who = Who::User { address, name: name.trim().to_string(), sid: String::new() };
                }
            }
            if !seen.insert(w.who.key()) {
                return Err(CmdError::Params(format!("{} is there twice", w.who.shown())));
            }
            w.said = None;
            w.unreadable = false;
            out.push(w);
        }
        // Default and Anonymous are always there: one left out goes back as it was, unless it was
        // read oddly (it would go back as the least of its rights, unseen).
        for r in read.entries.iter().filter(|r| r.who.is_everyone()) {
            if seen.insert(r.who.key()) {
                if r.unreadable {
                    return Err(CmdError::Disabled(format!("{} has rights the server gave oddly: choose their level again first", r.who.shown())));
                }
                out.push(r.clone());
            }
        }
        Ok((v, read, out))
    }

    /// Write `wanted` as the folder's permissions: without `confirm`, only the summary of what
    /// would change (nothing is written); with it, written, then read again.
    pub fn set_folder_permissions(&mut self, wanted: Vec<Permission>, confirm: bool) -> CmdResult {
        self.write_permissions(wanted, confirm, None)
    }

    fn write_permissions(&mut self, wanted: Vec<Permission>, confirm: bool, share: Option<ShareNotice>) -> CmdResult {
        let (v, read, set) = self.permissions_to_write(wanted)?;
        let changes = permission_changes(&read, &set);
        let widened = everyone_widened(read.calendar, &set);
        if changes.is_empty() {
            // Already as asked: a share's notice can go at once (the server said so last).
            if confirm && let Some(share) = share {
                let id = self.open_share_notice(&v.account, &share)?;
                if let Some(view) = self.permissions.as_mut() {
                    view.notice_opened = Some(id);
                }
                return Ok(serde_json::json!({"changes": [], "notice": id}));
            }
            return Ok(serde_json::json!({"changes": [], "nothing": true}));
        }
        if !confirm {
            return Ok(
                serde_json::json!({"changes": changes, "widened": widened, "confirm": "nothing is written until this is run again with confirm: true"}),
            );
        }
        log::info!("{}: {} folder permissions written ({} changes)", v.account, v.folder.kind(), changes.len());
        if let Some(view) = self.permissions.as_mut() {
            view.writing = true;
            view.error = None;
            view.gaps = None;
            view.asked = Some(set.clone());
            view.share = share;
            view.notice_opened = None;
        }
        // The set the summary was made on goes with it: the server is held to it just before
        // the write, and someone given rights since isn't taken off unseen.
        self.jobs.push(Job::FolderPermissions { account: v.account.clone(), ask: v.ask, folder: v.folder.clone(), set: Some(set), seen: Some(read) });
        Ok(serde_json::json!({"writing": true, "changes": changes, "widened": widened}))
    }

    /// Share the folder open in the window with `email` at `level` (a calendar: availability,
    /// with subject and place, everything, or editing; contacts: reading or editing): the same
    /// write for that person, and once the server has it a notice to them opened as a draft,
    /// `subject` and `body` its words. Nothing is sent.
    pub fn share_folder(&mut self, kind: &str, id: &str, email: &str, level: &str, notice: (&str, &str), confirm: bool) -> CmdResult {
        let v = self.permissions.clone().ok_or_else(|| CmdError::Disabled("open the folder's permissions first".into()))?;
        let calendar = match (&v.folder, kind) {
            (PermissionFolder::Calendar { id: x }, "calendar") if x == id => true,
            (PermissionFolder::Contacts { id: x }, "contacts") if x == id => false,
            _ => return Err(CmdError::Disabled("open this folder's permissions first".into())),
        };
        let level = Level::from_name(level).ok_or_else(|| CmdError::Params(format!("not a level: {level}")))?;
        let offered: &[Level] = if calendar {
            &[Level::FreeBusyTimeOnly, Level::FreeBusyTimeAndSubjectAndLocation, Level::Reviewer, Level::Editor]
        } else {
            &[Level::Reviewer, Level::Editor]
        };
        if !offered.contains(&level) {
            return Err(CmdError::Params(format!("a share gives one of: {}", offered.iter().map(|l| l.ews()).collect::<Vec<_>>().join(", "))));
        }
        let email = one_address(email).ok_or_else(|| CmdError::Params(format!("not an email address: {email}")))?;
        let read = v.read.clone().ok_or_else(|| CmdError::Disabled("wait for the server's answer".into()))?;
        let who = Who::User { address: email.clone(), name: String::new(), sid: String::new() };
        let mut wanted = read.entries.clone();
        let rights = level.rights().unwrap_or_default();
        match wanted.iter_mut().find(|p| p.who.key() == who.key()) {
            Some(p) => p.rights = rights,
            None => wanted.push(Permission { who, rights, said: None, unreadable: false }),
        }
        let subject: String = notice.0.chars().map(|c| if c.is_control() { ' ' } else { c }).take(NOTICE_SUBJECT).collect();
        let body: String = notice.1.chars().take(NOTICE_BODY).collect();
        let share = ShareNotice { email, level, subject: subject.trim().to_string(), body };
        self.write_permissions(wanted, confirm, Some(share))
    }

    /// The notice of a share, opened as a new message to the person from the folder's account:
    /// left for the user to read and send. Its compose id.
    fn open_share_notice(&mut self, account: &str, share: &ShareNotice) -> Result<u64, CmdError> {
        let c = self.new_compose(Some(account))?;
        c.to = share.email.clone();
        c.subject = share.subject.clone();
        let signature = std::mem::take(&mut c.body);
        c.set_text(format!("{}{signature}", share.body));
        let (id, window) = (c.id, c.window);
        if !window {
            self.module = crate::Module::Mail;
        }
        Ok(id)
    }

    /// The server's answer about a folder's permissions came in.
    pub(in crate::session) fn permissions_read(&mut self, account: &str, ask: u64, read: Option<PermissionSet>, wrote: bool, error: Option<String>) {
        let Some(v) = self.permissions.as_mut().filter(|v| v.ask == ask && v.account == account) else { return };
        let after_write = v.writing;
        v.loading = false;
        v.writing = false;
        v.revision = v.revision.wrapping_add(1);
        v.error = error;
        // Nothing written: the permissions had changed since they were read. What the server has
        // now is shown, to be looked at and confirmed again; no gap, no share's notice.
        let changed = after_write && !wrote && v.error.as_deref() == Some(PERMISSIONS_CHANGED);
        if changed {
            v.asked = None;
            v.share = None;
        }
        if let (true, Some(asked), Some(got), Some(before)) = (after_write, v.asked.as_ref(), read.as_ref(), v.read.as_ref()) {
            v.gaps = Some(permission_gaps(asked, before, got));
        }
        // Read again: what a write came to is no longer what's listed.
        if !after_write || changed {
            v.gaps = None;
            v.asked = None;
        }
        v.read = read;
        // A share's notice, only once the server lists the person as given.
        let share = v.share.take();
        let given = |v: &PermissionsView, s: &ShareNotice| {
            let who = Who::User { address: s.email.clone(), name: String::new(), sid: String::new() };
            wrote && v.read.as_ref().and_then(|r| r.get(&who)).is_some_and(|p| Some(p.rights) == s.level.rights())
        };
        if let Some(s) = share.filter(|s| given(v, s)) {
            let account = v.account.clone();
            match self.open_share_notice(&account, &s) {
                Ok(id) => {
                    if let Some(v) = self.permissions.as_mut() {
                        v.notice_opened = Some(id);
                    }
                }
                Err(e) => {
                    if let Some(v) = self.permissions.as_mut() {
                        v.error = Some(e.to_string());
                    }
                }
            }
        }
    }

    /// The entries of `v` as a command gives them, checked.
    pub fn permission_entries(&self, v: &serde_json::Value) -> Result<Vec<Permission>, CmdError> {
        let calendar = self.permissions.as_ref().is_some_and(|p| p.folder.is_calendar());
        let list = v.get("entries").and_then(|e| e.as_array()).ok_or_else(|| CmdError::Params("give the entries".into()))?;
        if list.len() > MAX_PERMISSIONS {
            return Err(CmdError::Params(format!("at most {MAX_PERMISSIONS} people")));
        }
        list.iter().map(|e| entry_of(e, calendar)).collect()
    }
}
