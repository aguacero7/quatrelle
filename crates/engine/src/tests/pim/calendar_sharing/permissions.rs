// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Engine tests: a folder's permissions on an Exchange server — which folders have them, read,
//! written only with `confirm` after the summary, the set written being the one read with the
//! user's changes alone, what the server didn't do said — and a calendar shared, its notice a
//! draft opened only once the server confirms.

use quatrelle_model::job::{Job, Level, Permission, PermissionFolder, PermissionGap, PermissionSet, Who};
use quatrelle_model::pim::{BookInfo, CalendarInfo, TaskListInfo};
use quatrelle_model::{Event, Folder, FolderRole, SyncStatus};

use super::*;

fn user(address: &str) -> Who {
    Who::User { address: address.into(), name: String::new(), sid: String::new() }
}

fn at(who: Who, level: Level) -> Permission {
    Permission { who, rights: level.rights().unwrap_or_default(), said: None, unreadable: false }
}

/// An on-premises Exchange account, connected, with its Inbox, its calendars (its own, another
/// of its own, a colleague's), its address books and task lists.
fn exchange(name: &str) -> (Session, String) {
    let mut s = Session::open(Some(temp(name)), quatrelle_model::dates::Clock::new(NOW, 0));
    let id = s
        .run("account.add", &json!({"email": "zoe@contoso.example", "password": "pw", "ews": "https://mail.contoso.example/EWS/Exchange.asmx"}))
        .unwrap()["account"]
        .as_str()
        .unwrap()
        .to_string();
    let inbox = Folder { account: id.clone(), path: "INBOX".into(), role: FolderRole::Inbox, selectable: true, ..Default::default() };
    let shared = Folder {
        account: id.clone(),
        path: "ana@contoso.example/Inbox".into(),
        mailbox: Some("ana@contoso.example".into()),
        selectable: true,
        ..Default::default()
    };
    s.apply(Event::Folders { account: id.clone(), folders: vec![inbox, shared] });
    s.apply(Event::Status { account: id.clone(), status: SyncStatus::Online { at: 1 } });
    let p = s.pim_mut(&id);
    p.calendars = vec![
        CalendarInfo { id: "ews:calendar".into(), name: "Calendar".into(), main: true, ..Default::default() },
        CalendarInfo { id: "ews:folder:C2".into(), name: "Team".into(), ..Default::default() },
        CalendarInfo { id: "shared:ana@contoso.example".into(), name: "Ana".into(), read_only: true, ..Default::default() },
    ];
    p.books = vec![
        BookInfo { id: "ews:contacts".into(), name: "Contacts".into(), ..Default::default() },
        BookInfo { id: "public:P1".into(), name: "Everyone".into(), read_only: true, ..Default::default() },
    ];
    p.task_lists = vec![
        TaskListInfo { id: "ews:tasks:T1".into(), name: "Errands".into(), ..Default::default() },
        TaskListInfo { id: "local:1".into(), name: "Here".into(), ..Default::default() },
    ];
    s.take_jobs();
    (s, id)
}

/// The window opened on `folder` and the server's answer `set` given to it.
fn opened(s: &mut Session, account: &str, kind: &str, id: &str, set: PermissionSet) -> u64 {
    s.run("folder.permissions", &json!({"account": account, "kind": kind, "id": id})).unwrap();
    let ask = match s.take_jobs().as_slice() {
        [Job::FolderPermissions { ask, set: None, .. }] => *ask,
        other => panic!("{other:?}"),
    };
    s.apply(Event::FolderPermissions { account: account.into(), ask, read: Some(set), wrote: false, error: None });
    ask
}

fn calendar_set() -> PermissionSet {
    PermissionSet {
        calendar: true,
        entries: vec![at(Who::Default, Level::FreeBusyTimeOnly), at(Who::Anonymous, Level::None), at(user("bo@contoso.example"), Level::Editor)],
        ..Default::default()
    }
}

#[test]
fn only_the_accounts_own_folders_on_exchange_have_permissions_here() {
    let (mut s, id) = exchange("perm-which");
    let refused = |s: &Session, f: PermissionFolder| s.permissions_refused(&id, &f);
    use crate::PermissionsRefusal as R;
    assert_eq!(refused(&s, PermissionFolder::Mail { path: "INBOX".into() }), None);
    assert_eq!(refused(&s, PermissionFolder::Mail { path: "ana@contoso.example/Inbox".into() }), Some(R::NotOwn));
    assert_eq!(refused(&s, PermissionFolder::Mail { path: "Nowhere".into() }), Some(R::NoFolder));
    assert_eq!(refused(&s, PermissionFolder::Calendar { id: "ews:calendar".into() }), None);
    assert_eq!(refused(&s, PermissionFolder::Calendar { id: "ews:folder:C2".into() }), None);
    assert_eq!(refused(&s, PermissionFolder::Calendar { id: "shared:ana@contoso.example".into() }), Some(R::NotOwn));
    assert_eq!(refused(&s, PermissionFolder::Contacts { id: "ews:contacts".into() }), None);
    assert_eq!(refused(&s, PermissionFolder::Contacts { id: "public:P1".into() }), Some(R::NotOwn));
    assert_eq!(refused(&s, PermissionFolder::Tasks { id: String::new() }), None);
    assert_eq!(refused(&s, PermissionFolder::Tasks { id: "ews:tasks:T1".into() }), None);
    assert_eq!(refused(&s, PermissionFolder::Tasks { id: "local:1".into() }), Some(R::Local));
    // Not connected: refused, nothing asked.
    s.apply(Event::Status { account: id.clone(), status: SyncStatus::Offline });
    assert_eq!(refused(&s, PermissionFolder::Mail { path: "INBOX".into() }), Some(R::Offline));
    assert!(matches!(s.run("folder.permissions", &json!({"account": id, "kind": "mail", "id": "INBOX"})), Err(CmdError::Disabled(_))));
    assert!(s.take_jobs().is_empty() && s.permissions.is_none());
    assert!(matches!(s.run("folder.permissions", &json!({"account": id, "kind": "drawer", "id": "x"})), Err(CmdError::Params(_))));
    // An account that isn't Exchange.
    let mut sample = sample_session("perm-imap");
    let account = sample.accounts.first().map(|a| a.config.id.clone()).unwrap();
    assert_eq!(sample.permissions_refused(&account, &PermissionFolder::Mail { path: "INBOX".into() }), Some(R::NotExchange));
    assert!(sample.run("folder.permissions", &json!({"account": account, "kind": "mail", "id": "INBOX"})).is_err());
    done(sample);
    done(s);
}

#[test]
fn nothing_is_written_without_confirm_and_what_goes_is_what_was_read_with_the_changes() {
    let (mut s, id) = exchange("perm-write");
    let ask = opened(&mut s, &id, "calendar", "ews:calendar", calendar_set());
    // A late answer to another window is dropped.
    s.apply(Event::FolderPermissions { account: id.clone(), ask: ask + 50, read: Some(PermissionSet::default()), wrote: false, error: None });
    let v = s.permissions.as_ref().unwrap();
    assert_eq!((v.name.as_str(), v.loading, v.read.as_ref().map(|r| r.entries.len())), ("Calendar", false, Some(3)));

    // Anne added, Bo taken off, Default and Anonymous left out of what's given (they go back as read).
    let entries = json!({"entries": [{"who": {"kind": "user", "address": " Anne@Contoso.example "}, "level": "reviewer"}]});
    let summary = s.run("folder.setPermissions", &entries).unwrap();
    assert!(s.take_jobs().is_empty(), "nothing written without confirm");
    let changes = summary["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 2, "{summary}");
    assert_eq!(changes[0]["change"], "added");
    assert_eq!(changes[1]["change"], "removed");
    assert!(summary["widened"].as_array().unwrap().is_empty());
    let mut confirmed = entries.clone();
    confirmed["confirm"] = json!(true);
    s.run("folder.setPermissions", &confirmed).unwrap();
    let set = match s.take_jobs().as_slice() {
        [Job::FolderPermissions { set: Some(set), folder: PermissionFolder::Calendar { .. }, .. }] => set.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(set, [at(user("anne@contoso.example"), Level::Reviewer), at(Who::Default, Level::FreeBusyTimeOnly), at(Who::Anonymous, Level::None)]);
    assert!(s.permissions.as_ref().unwrap().writing);
    // A second write meanwhile waits for the answer.
    assert!(matches!(s.run("folder.setPermissions", &confirmed), Err(CmdError::Disabled(_))));

    // The server kept Bo and gave Anne less: said, and the screen shows the server's set.
    let got = PermissionSet {
        calendar: true,
        entries: vec![
            at(Who::Default, Level::FreeBusyTimeOnly),
            at(Who::Anonymous, Level::None),
            at(user("anne@contoso.example"), Level::FreeBusyTimeOnly),
            at(user("bo@contoso.example"), Level::Editor),
        ],
        ..Default::default()
    };
    s.apply(Event::FolderPermissions { account: id.clone(), ask, read: Some(got.clone()), wrote: true, error: None });
    let v = s.permissions.as_ref().unwrap();
    assert!(!v.writing && v.read.as_ref() == Some(&got));
    assert_eq!(
        v.gaps.clone().unwrap(),
        [
            PermissionGap::Other { who: user("anne@contoso.example"), asked: Level::Reviewer, got: Level::FreeBusyTimeOnly },
            PermissionGap::Kept { who: user("bo@contoso.example"), level: Level::Editor },
        ]
    );
    // Everyone given more than availability: the summary says so.
    let wide = s.run("folder.setPermissions", &json!({"entries": [{"who": {"kind": "default"}, "level": "reviewer"}, {"who": {"kind": "user", "address": "bo@contoso.example"}, "level": "editor"}]})).unwrap();
    assert_eq!(wide["widened"], json!([{"kind": "default"}]), "{wide}");
    // A write refused: what the server still has is shown, with why.
    s.run(
        "folder.setPermissions",
        &json!({"entries": [{"who": {"kind": "user", "address": "bo@contoso.example"}, "level": "none"}], "confirm": true}),
    )
    .unwrap();
    s.take_jobs();
    s.apply(Event::FolderPermissions {
        account: id.clone(),
        ask,
        read: Some(got.clone()),
        wrote: false,
        error: Some("the server refused: ErrorAccessDenied".into()),
    });
    let v = s.permissions.as_ref().unwrap();
    assert!(v.error.is_some() && v.read.as_ref() == Some(&got));
    s.run("folder.closePermissions", &json!({})).unwrap();
    assert!(s.permissions.is_none());
    done(s);
}

#[test]
fn a_set_that_cant_go_back_whole_or_a_wrong_entry_is_refused() {
    let (mut s, id) = exchange("perm-refused");
    let write = |s: &mut Session, entries: serde_json::Value| s.run("folder.setPermissions", &json!({"entries": entries, "confirm": true}));
    // Not open yet.
    assert!(matches!(write(&mut s, json!([])), Err(CmdError::Disabled(_))));
    opened(
        &mut s,
        &id,
        "mail",
        "INBOX",
        PermissionSet { entries: vec![at(Who::Default, Level::None), at(Who::Anonymous, Level::None)], ..Default::default() },
    );
    for bad in [
        json!([{"who": {"kind": "user", "address": "not an address"}, "level": "author"}]),
        json!([{"who": {"kind": "user", "address": "zoe@contoso.example"}, "level": "author"}]),
        json!([{"who": {"kind": "user", "address": "a@contoso.example"}, "level": "author"}, {"who": {"kind": "user", "address": "A@contoso.example"}, "level": "editor"}]),
        json!([{"who": {"kind": "user", "address": "a@contoso.example"}, "level": "freeBusyTimeOnly"}]),
        json!([{"who": {"kind": "user", "address": "a@contoso.example"}, "rights": {"read": "timeOnly"}}]),
        json!([{"who": {"kind": "user", "address": "a@contoso.example"}, "level": "boss"}]),
        json!([{"who": {"kind": "user", "address": "a@contoso.example"}}]),
        json!([{"who": {"kind": "user", "sid": "S-1-5-9"}, "level": "author"}]),
        json!([{"who": {"kind": "external", "identity": "x"}, "level": "author"}]),
        json!([{"level": "author"}]),
    ] {
        assert!(write(&mut s, bad.clone()).is_err(), "{bad}");
    }
    assert!(s.take_jobs().is_empty(), "nothing written");
    // Rights right by right are taken as they are.
    let custom = json!([{"who": {"kind": "user", "address": "a@contoso.example"}, "rights": {"createItems": true, "folderVisible": true, "read": "fullDetails"}}]);
    let summary = s.run("folder.setPermissions", &json!({"entries": custom})).unwrap();
    assert_eq!(summary["changes"][0]["level"], "custom", "{summary}");
    // A set read cut, with someone twice, or with someone who can't be named: never written.
    for set in [
        PermissionSet { entries: vec![at(Who::Default, Level::None)], cut: true, ..Default::default() },
        PermissionSet { entries: vec![at(user("a@x.example"), Level::Author), at(user("a@x.example"), Level::Reviewer)], ..Default::default() },
        PermissionSet {
            entries: vec![at(Who::User { address: String::new(), name: "Old".into(), sid: String::new() }, Level::Author)],
            ..Default::default()
        },
    ] {
        opened(&mut s, &id, "mail", "INBOX", set);
        assert!(matches!(write(&mut s, json!([{"who": {"kind": "default"}, "level": "none"}])), Err(CmdError::Disabled(_))));
    }
    // A right the server gave oddly can't go back as it came; changed, it can.
    let odd = Permission { unreadable: true, ..at(user("odd@x.example"), Level::Reviewer) };
    opened(&mut s, &id, "mail", "INBOX", PermissionSet { entries: vec![at(Who::Default, Level::None), odd], ..Default::default() });
    assert!(write(&mut s, json!([{"who": {"kind": "user", "address": "odd@x.example"}, "level": "reviewer"}])).is_err());
    assert!(write(&mut s, json!([{"who": {"kind": "user", "address": "odd@x.example"}, "level": "author"}])).is_ok());
    let Some(Job::FolderPermissions { set: Some(set), .. }) = s.take_jobs().pop() else { panic!("written") };
    assert!(set.iter().all(|p| !p.unreadable && p.said.is_none()));
    done(s);
}

#[test]
fn a_calendar_shared_opens_its_notice_only_once_the_server_has_it() {
    let (mut s, id) = exchange("perm-share");
    let share = |level: &str, confirm: bool| json!({"calendar": "ews:calendar", "email": "anne@contoso.example", "level": level, "subject": "My calendar\r\nBcc: x", "body": "You can see my calendar now.", "confirm": confirm});
    // The permissions are read first.
    assert!(matches!(s.run("calendar.share", &share("reviewer", false)), Err(CmdError::Disabled(_))));
    let ask = opened(&mut s, &id, "calendar", "ews:calendar", calendar_set());
    // What a share gives is one of four.
    assert!(s.run("calendar.share", &share("owner", true)).is_err());
    assert!(
        s.run("contacts.share", &json!({"book": "ews:contacts", "email": "anne@contoso.example", "level": "reviewer"})).is_err(),
        "not the folder open"
    );
    let summary = s.run("calendar.share", &share("reviewer", false)).unwrap();
    assert_eq!(summary["changes"].as_array().map(Vec::len), Some(1), "only Anne added: {summary}");
    assert!(s.take_jobs().is_empty());
    let drafts = s.composes.len() + usize::from(s.compose.is_some());
    s.run("calendar.share", &share("reviewer", true)).unwrap();
    let Some(Job::FolderPermissions { set: Some(set), .. }) = s.take_jobs().pop() else { panic!("written") };
    assert_eq!(set.len(), 4, "the others as they were, and Anne");
    // The server didn't give it: no notice.
    s.apply(Event::FolderPermissions { account: id.clone(), ask, read: Some(calendar_set()), wrote: true, error: None });
    assert_eq!(s.composes.len() + usize::from(s.compose.is_some()), drafts);
    assert!(s.permissions.as_ref().unwrap().notice_opened.is_none());
    // Again, and this time it did: the notice opens as a draft to Anne, nothing sent.
    s.run("calendar.share", &share("reviewer", true)).unwrap();
    let Some(Job::FolderPermissions { set: Some(set), .. }) = s.take_jobs().pop() else { panic!("written") };
    s.apply(Event::FolderPermissions {
        account: id.clone(),
        ask,
        read: Some(PermissionSet { calendar: true, entries: set, ..Default::default() }),
        wrote: true,
        error: None,
    });
    let opened_id = s.permissions.as_ref().unwrap().notice_opened.unwrap();
    let c = s.compose.as_ref().filter(|c| c.id == opened_id).unwrap();
    assert_eq!(c.to, "anne@contoso.example");
    assert!(!c.subject.contains(['\r', '\n']) && c.subject.starts_with("My calendar"));
    assert!(c.body.starts_with("You can see my calendar now."));
    assert!(!s.take_jobs().iter().any(|j| matches!(j, Job::Send { .. })), "nothing sent");
    // Shared already at that level: the notice opens at once.
    s.compose = None;
    s.run("calendar.share", &share("reviewer", true)).unwrap();
    assert!(s.take_jobs().is_empty() && s.compose.is_some());
    done(s);
}

/// A write carries the set the summary was made on; the worker, finding the server's otherwise
/// just before writing, wrote nothing: what it has now is shown, no gap and no notice, and the
/// next write goes on what was shown last. A read again clears what a write came to; Default
/// read oddly and left out isn't written back as the least of its rights.
#[test]
fn a_write_goes_with_the_set_it_was_shown_against() {
    let (mut s, id) = exchange("perm-changed");
    let ask = opened(&mut s, &id, "calendar", "ews:calendar", calendar_set());
    let anne = json!({"entries": [{"who": {"kind": "user", "address": "anne@contoso.example"}, "level": "reviewer"}, {"who": {"kind": "user", "address": "bo@contoso.example"}, "level": "editor"}], "confirm": true});
    s.run("folder.setPermissions", &anne).unwrap();
    let seen = match s.take_jobs().as_slice() {
        [Job::FolderPermissions { set: Some(_), seen, .. }] => seen.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(seen, Some(calendar_set()), "the set the summary was made on");
    // Someone was given rights meanwhile, in Outlook: nothing written, the server's set shown.
    let mut now = calendar_set();
    now.entries.push(at(user("cy@contoso.example"), Level::Reviewer));
    let changed = quatrelle_model::job::PERMISSIONS_CHANGED.to_string();
    s.apply(Event::FolderPermissions { account: id.clone(), ask, read: Some(now.clone()), wrote: false, error: Some(changed.clone()) });
    let v = s.permissions.as_ref().unwrap();
    assert!(!v.writing && v.read.as_ref() == Some(&now) && v.error.as_ref() == Some(&changed));
    assert!(v.gaps.is_none() && v.asked.is_none(), "no gap from a write that wasn't made");
    // Confirmed again on what's shown now: it goes with that set.
    let again = json!({"entries": [{"who": {"kind": "user", "address": "anne@contoso.example"}, "level": "reviewer"}, {"who": {"kind": "user", "address": "bo@contoso.example"}, "level": "editor"}, {"who": {"kind": "user", "address": "cy@contoso.example"}, "level": "reviewer"}], "confirm": true});
    s.run("folder.setPermissions", &again).unwrap();
    let Some(Job::FolderPermissions { seen: Some(seen), .. }) = s.take_jobs().pop() else { panic!("written") };
    assert_eq!(seen, now);
    // Written, Anne given less: a gap; read again later, what the write came to goes.
    let mut got = now.clone();
    got.entries.push(at(user("anne@contoso.example"), Level::FreeBusyTimeOnly));
    s.apply(Event::FolderPermissions { account: id.clone(), ask, read: Some(got.clone()), wrote: true, error: None });
    assert!(s.permissions.as_ref().unwrap().gaps.as_ref().is_some_and(|g| !g.is_empty()));
    s.run("folder.rereadPermissions", &json!({})).unwrap();
    s.take_jobs();
    s.apply(Event::FolderPermissions { account: id.clone(), ask, read: Some(got), wrote: false, error: None });
    let v = s.permissions.as_ref().unwrap();
    assert!(v.gaps.is_none() && v.asked.is_none(), "a read again isn't a write's answer");
    // Default read oddly and left out of what's written: refused, not written as the least.
    let odd = Permission { unreadable: true, ..at(Who::Default, Level::Reviewer) };
    opened(&mut s, &id, "mail", "INBOX", PermissionSet { entries: vec![odd, at(Who::Anonymous, Level::None)], ..Default::default() });
    let only_anne = json!({"entries": [{"who": {"kind": "user", "address": "anne@contoso.example"}, "level": "reviewer"}], "confirm": true});
    assert!(matches!(s.run("folder.setPermissions", &only_anne), Err(CmdError::Disabled(_))));
    assert!(s.take_jobs().is_empty());
    done(s);
}
