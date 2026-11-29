// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! The session: a folder copied, with every folder in it, into another folder of the same
//! account (Folder › Copy folder), on its server. IMAP: folder by folder, each copy made, then
//! its messages copied a batch at a time (`UID COPY`); Exchange (EWS): all of it at once
//! (`CopyFolder`). The engine drives it a step at a time ([`Job::CopyFolder`]), so a connection
//! that drops goes on from the last step the server confirmed, and Cancel all stops it between
//! two steps. Each answer says where the server stands ([`CopyMark`]), which the next step
//! carries: tried again, a step takes its batch as copied only when the server shows exactly it
//! arrived, and stops the copy, saying so, when that can't be told. Nothing is ever taken
//! from the folder copied. Microsoft 365, JMAP, POP and the mailboxes kept on this computer are
//! refused, saying why; so is a copy past the bounds ([`COPY_MAX_FOLDERS`],
//! [`COPY_MAX_DEPTH`], [`COPY_MAX_MESSAGES`]).

use super::*;
use quatrelle_model::job::{COPY_MAX_DEPTH, COPY_MAX_FOLDERS, COPY_MAX_MESSAGES, CopyMark};

/// How many times a step goes again after the connection dropped before the copy gives up.
const LOST_TRIES: u8 = 5;

/// How long a step may wait for its answer (behind a long sync, say) before, at the account's
/// next word that it is online, it goes again (tried again, it first looks whether it landed).
const STEP_WAIT_SECS: i64 = 15 * 60;

/// Why a copy isn't made beside a folder of its name (the worker says the same when the server
/// has one the cache didn't): the interface's catalogs know each refusal's wording whole.
pub(crate) const COPY_HOMONYM: &str = "there is already a folder of that name there";

/// A folder copy on its way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FolderCopy {
    pub(crate) account: String,
    /// The folder copied, and its copy (their paths).
    pub(crate) from: String,
    pub(crate) to: String,
    /// Each folder to copy and its copy, parents first, and whether it holds messages to copy
    /// (Exchange: the folder alone, copied whole).
    pairs: Vec<(String, String, bool)>,
    whole: bool,
    /// The pair being copied, and where it is: the last of its UIDs copied, how it's numbered,
    /// where its server stood at the last answer, whether its copy is made.
    at: usize,
    after: u32,
    validity: u32,
    mark: CopyMark,
    made: bool,
    /// Messages copied in all, and how many the folders said they held.
    pub(crate) copied: u64,
    pub(crate) total: u64,
    /// The step out (its `ask`) and when it went; whether the next one is tried again, and how
    /// many times the connection dropped under one.
    out: Option<(u64, i64)>,
    retry: bool,
    lost: u8,
}

impl Session {
    /// Why this account's folders can't be copied from here, when they can't: only IMAP and
    /// Exchange (EWS) servers copy them.
    pub fn folder_copy_refused(&self, account: &str) -> Option<&'static str> {
        let Some(a) = self.account(account) else { return Some("no such account") };
        let c = &a.config;
        if a.is_local() {
            Some("a mailbox kept on this computer doesn't copy folders from here yet")
        } else if c.pop.is_some() {
            Some("a POP account keeps its folders on this computer: they aren't copied from here")
        } else if c.graph.is_some() {
            Some("copying a folder isn't offered for Microsoft 365 yet")
        } else if c.jmap.is_some() {
            Some("copying a folder isn't offered for this server (JMAP) yet")
        } else {
            None
        }
    }

    /// Copy a folder and every folder in it into `parent` (`None`: the account's top) of the
    /// same account, on its server: the copy keeps the folder's name, beside nothing of that
    /// name. Nothing is taken from the folder copied. Its messages show once the copy's folders
    /// are read, at the end.
    pub fn copy_folder(&mut self, account: &str, path: &str, parent: Option<&str>) -> CmdResult {
        if let Some(why) = self.folder_copy_refused(account) {
            return Err(CmdError::Disabled(why.into()));
        }
        self.refuse_archive_folder(account, path)?;
        if let Some(p) = parent {
            self.refuse_archive_folder(account, p)?;
        }
        let f = self.user_folder(account, path)?;
        let own = |s: &Session, p: &str| s.account(account).is_some_and(|a| a.folder_mailbox(p).is_none()) && !quatrelle_model::is_public_folder(p);
        if f.mailbox.is_some() || !own(self, path) {
            return Err(CmdError::Failed("only the account's own folders are copied, not another mailbox's".into()));
        }
        let d = f.delimiter.or(self.delimiter(account)).ok_or_else(|| CmdError::Failed("this server has no subfolders".into()))?;
        let parent = match parent {
            Some(p) => {
                let Some(to) = self.folder(account, p) else { return Err(CmdError::Params(format!("no folder `{p}`"))) };
                if to.mailbox.is_some() || !own(self, p) {
                    return Err(CmdError::Failed("only the account's own folders are copied, not another mailbox's".into()));
                }
                if quatrelle_model::is_within(p, path, Some(d)) {
                    return Err(CmdError::Params("a folder can't be copied into itself".into()));
                }
                Some(p.to_string())
            }
            None => self.top_parent(account),
        };
        if self.work.copies.iter().any(|c| c.account == account) {
            return Err(CmdError::Disabled("a folder of this account is being copied: once it's done, copy the next".into()));
        }
        let leaf = path.rsplit(d).next().unwrap_or(path);
        let to = match &parent {
            Some(p) => format!("{p}{d}{leaf}"),
            None => leaf.to_string(),
        };
        if self.folder(account, &to).is_some() {
            return Err(CmdError::Params(COPY_HOMONYM.into()));
        }
        // The folder and every folder in it, parents first, within the bounds.
        let mut tree: Vec<Folder> = self
            .account(account)
            .map(|a| a.folders.iter().filter(|x| quatrelle_model::is_within(&x.path, path, Some(d))).cloned().collect())
            .unwrap_or_default();
        let depth = |p: &str| p.matches(d).count();
        tree.sort_by(|a, b| depth(&a.path).cmp(&depth(&b.path)).then_with(|| a.path.cmp(&b.path)));
        let below = tree.iter().map(|x| depth(&x.path).saturating_sub(depth(path))).max().unwrap_or(0);
        let total: u64 = tree.iter().map(|x| u64::from(x.total)).sum();
        if tree.len() > COPY_MAX_FOLDERS {
            return Err(CmdError::Failed(format!("it holds more folders than one copy takes ({COPY_MAX_FOLDERS})")));
        }
        if below > COPY_MAX_DEPTH {
            return Err(CmdError::Failed(format!("its folders go deeper than one copy takes ({COPY_MAX_DEPTH} levels)")));
        }
        if total > COPY_MAX_MESSAGES {
            return Err(CmdError::Failed(format!("it holds more messages than one copy takes ({COPY_MAX_MESSAGES})")));
        }
        let whole = self.account(account).is_some_and(|a| a.config.ews.is_some());
        let pairs: Vec<(String, String, bool)> = if whole {
            vec![(path.to_string(), to.clone(), f.selectable)]
        } else {
            tree.iter().filter_map(|x| Some((x.path.clone(), quatrelle_model::rebase_path(&x.path, path, &to, Some(d))?, x.selectable))).collect()
        };
        let folders = pairs.len();
        self.work.copies.push(FolderCopy {
            account: account.to_string(),
            from: path.to_string(),
            to: to.clone(),
            pairs,
            whole,
            at: 0,
            after: 0,
            validity: 0,
            mark: CopyMark::default(),
            made: false,
            copied: 0,
            total,
            out: None,
            retry: false,
            lost: 0,
        });
        self.step_copies();
        Ok(serde_json::json!({ "copying": path, "to": to, "folders": folders, "messages": total }))
    }

    /// Send the next step of each copy that has none out, when its account is online; a step out
    /// too long, or lost with a connection stopped (`lost`: the account went offline), goes again.
    pub(crate) fn step_copies(&mut self) {
        let now = self.clock.now;
        let offline = self.prefs.work_offline;
        let mut copies = std::mem::take(&mut self.work.copies);
        // An account removed takes its copy with it.
        copies.retain(|c| self.account(&c.account).is_some());
        for c in &mut copies {
            let online = !offline && self.account(&c.account).is_some_and(|a| a.status.is_online());
            if let Some((_, sent)) = c.out
                && online
                && now.saturating_sub(sent) > STEP_WAIT_SECS
            {
                c.out = None;
                c.retry = true;
            }
            if c.out.is_some() || !online {
                continue;
            }
            let Some((from, to, messages)) = c.pairs.get(c.at).cloned() else { continue };
            self.work.asks = self.work.asks.wrapping_add(1);
            let ask = self.work.asks;
            c.out = Some((ask, now));
            self.jobs.push(Job::CopyFolder {
                account: c.account.clone(),
                ask,
                from,
                to,
                after: c.after,
                validity: c.validity,
                mark: c.mark,
                made: c.made,
                retry: c.retry,
                whole: c.whole,
                messages,
            });
        }
        self.work.copies = copies;
    }

    /// The account's connection stopped (gone offline, started again): a step out went with it,
    /// and goes again, tried again, once the account is back.
    pub(crate) fn copies_stopped(&mut self, account: &str) {
        for c in self.work.copies.iter_mut().filter(|c| c.account == account && c.out.is_some()) {
            c.out = None;
            c.retry = true;
        }
    }

    /// What a step of a copy did ([`Event::FolderCopied`]): the copy goes on to its next step,
    /// waits for the connection to come back, or ends, saying how.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn folder_copied(
        &mut self,
        account: &str,
        ask: u64,
        copied: u32,
        last: u32,
        validity: u32,
        made: bool,
        more: bool,
        error: Option<String>,
        lost: bool,
        mark: CopyMark,
    ) {
        // An answer to a step no longer awaited (cancelled, or sent again since): let go.
        let Some(i) = self.work.copies.iter().position(|c| c.account == account && c.out.is_some_and(|(a, _)| a == ask)) else { return };
        let Some(c) = self.work.copies.get_mut(i) else { return };
        c.out = None;
        if let Some(error) = error {
            if lost && c.lost < LOST_TRIES {
                c.lost += 1;
                c.retry = true;
                return;
            }
            let c = self.work.copies.remove(i);
            let name = self.folder(&c.account, &c.from).map(Folder::display_name).unwrap_or_else(|| c.from.clone());
            let n = c.copied.to_string();
            self.notice_with(
                "Copying {folder} stopped after {n} messages, nothing taken from it: {error}",
                &[("folder", &name), ("n", &n), ("error", &error)],
                true,
            );
            self.jobs.push(Job::SyncAll { account: c.account });
            return;
        }
        c.retry = false;
        c.lost = 0;
        c.made = made;
        c.validity = validity;
        c.after = last;
        // Where the server stands now, as it says: what a step tried again is held to.
        c.mark = mark;
        c.copied = c.copied.saturating_add(u64::from(copied));
        if c.whole || !more {
            c.at += 1;
            (c.after, c.validity, c.mark, c.made) = (0, 0, CopyMark::default(), false);
        }
        let past = c.copied > COPY_MAX_MESSAGES;
        if c.at < c.pairs.len() && !past {
            self.step_copies();
            return;
        }
        let c = self.work.copies.remove(i);
        let name = self.folder(&c.account, &c.from).map(Folder::display_name).unwrap_or_else(|| c.from.clone());
        if past {
            let max = COPY_MAX_MESSAGES.to_string();
            self.notice_with("Copying {folder} stopped at {max} messages, as many as one copy takes", &[("folder", &name), ("max", &max)], true);
        } else if c.whole {
            self.notice_with("{folder} copied", &[("folder", &name)], false);
        } else {
            let n = c.copied.to_string();
            self.notice_with("{folder} copied, with {n} messages", &[("folder", &name), ("n", &n)], false);
        }
        // The copies' folders read, and their mail.
        self.jobs.push(Job::SyncAll { account: c.account });
    }

    /// Stop a copy between two steps (Cancel all): what was copied stays, nothing was taken from
    /// the folder copied. Its answer, when a step is out, is let go of.
    pub(crate) fn stop_copy(&mut self, account: &str) -> Option<String> {
        let i = self.work.copies.iter().position(|c| c.account == account)?;
        let c = self.work.copies.remove(i);
        let name = self.folder(&c.account, &c.from).map(Folder::display_name).unwrap_or_else(|| c.from.clone());
        let n = c.copied.to_string();
        self.notice_with("Copying {folder} cancelled after {n} messages; what was copied stays", &[("folder", &name), ("n", &n)], false);
        self.jobs.push(Job::SyncAll { account: c.account });
        Some(name)
    }
}
