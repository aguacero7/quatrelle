// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Engine tests: a folder copied with every folder in it into another of the same account
//! (Folder › Copy folder), a step at a time as the server answers: refused where it can't go,
//! waiting for the account to be online, going on after the connection dropped (tried again,
//! an answer no longer awaited let go of), stopped by a refusal or by Cancel all.

use super::*;
use quatrelle_model::job::CopyMark;

/// An IMAP account online, with Projects (three messages) holding 2026 (two), and Clients.
fn imap_session(name: &str) -> (Session, String) {
    let store = temp(name);
    let mut s = Session::open(Some(store), quatrelle_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "zoe@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let f = |p: &str, role, total| quatrelle_model::Folder {
        account: id.clone(),
        path: p.into(),
        delimiter: Some('/'),
        role,
        selectable: true,
        total,
        ..Default::default()
    };
    let folders = vec![
        f("INBOX", FolderRole::Inbox, 4),
        f("Trash", FolderRole::Trash, 0),
        f("Projects", FolderRole::Other, 3),
        f("Projects/2026", FolderRole::Other, 2),
        f("Clients", FolderRole::Other, 0),
    ];
    s.apply(Event::Folders { account: id.clone(), folders });
    s.apply(Event::Status { account: id.clone(), status: SyncStatus::Online { at: NOW } });
    s.take_jobs();
    (s, id)
}

/// The copy steps queued: (ask, from, to, after, what the copy held at the last answer, made,
/// retry).
fn steps(s: &mut Session) -> Vec<(u64, String, String, u32, u32, bool, bool)> {
    s.take_jobs()
        .into_iter()
        .filter_map(|j| match j {
            Job::CopyFolder { ask, from, to, after, mark, made, retry, .. } => Some((ask, from, to, after, mark.held, made, retry)),
            _ => None,
        })
        .collect()
}

/// The one copy step queued.
fn one_step(s: &mut Session) -> (u64, String, String, u32, u32, bool, bool) {
    let mut queued = steps(s);
    assert_eq!(queued.len(), 1, "one step at a time: {queued:?}");
    queued.remove(0)
}

/// A step's answer: `copied` more, up to UID `last`, `more` to come (the copy holding as many).
fn answer(s: &mut Session, id: &str, ask: u64, copied: u32, last: u32, more: bool) {
    answer_at(s, id, ask, copied, last, more, CopyMark { held: copied, ..CopyMark::default() });
}

/// A step's answer, the server standing at `mark`.
fn answer_at(s: &mut Session, id: &str, ask: u64, copied: u32, last: u32, more: bool, mark: CopyMark) {
    s.apply(Event::FolderCopied {
        account: id.into(),
        ask,
        from: String::new(),
        to: String::new(),
        copied,
        last,
        validity: 7,
        made: true,
        more,
        error: None,
        lost: false,
        mark,
    });
}

fn failed(s: &mut Session, id: &str, ask: u64, lost: bool) {
    s.apply(Event::FolderCopied {
        account: id.into(),
        ask,
        from: String::new(),
        to: String::new(),
        copied: 0,
        last: 0,
        validity: 0,
        made: false,
        more: true,
        error: Some("connection closed".into()),
        lost,
        mark: CopyMark::default(),
    });
}

fn done(s: Session) {
    let _ = std::fs::remove_dir_all(s.store.as_ref().unwrap().root());
}

#[test]
fn a_folder_is_copied_folder_by_folder_a_batch_at_a_time_as_the_server_answers() {
    let (mut s, id) = imap_session("copy-steps");
    let v = s.run("folder.copy", &json!({"account": id, "folder": "Projects", "parent": "Clients"})).unwrap();
    assert_eq!((v["to"].as_str(), v["folders"].as_u64(), v["messages"].as_u64()), (Some("Clients/Projects"), Some(2), Some(5)), "{v}");
    let first = steps(&mut s);
    let [(ask, from, to, 0, 0, false, false)] = first.as_slice() else { panic!("{first:?}") };
    assert_eq!((from.as_str(), to.as_str()), ("Projects", "Clients/Projects"));
    assert!(s.work_lines().iter().any(|l| l.kind == crate::WorkKind::CopyFolder && l.total == Some(5)));
    // The parent first, then the folder in it, a batch at a time.
    answer(&mut s, &id, *ask, 3, 3, false);
    let second = steps(&mut s);
    let [(ask, from, to, 0, 0, false, false)] = second.as_slice() else { panic!("{second:?}") };
    assert_eq!((from.as_str(), to.as_str()), ("Projects/2026", "Clients/Projects/2026"));
    answer(&mut s, &id, *ask, 1, 10, true);
    let third = steps(&mut s);
    let [(ask, _, _, 10, 1, true, false)] = third.as_slice() else { panic!("from UID 10 on, one there, its copy made: {third:?}") };
    answer(&mut s, &id, *ask, 1, 12, false);
    let jobs = s.take_jobs();
    assert!(jobs.iter().any(|j| matches!(j, Job::SyncAll { account } if *account == id)), "the copies read: {jobs:?}");
    assert!(!jobs.iter().any(|j| matches!(j, Job::CopyFolder { .. })), "done: {jobs:?}");
    assert!(s.notices.iter().any(|n| n.text == "Projects copied, with 5 messages"), "{:?}", s.notices);
    assert!(s.work_lines().iter().all(|l| l.kind != crate::WorkKind::CopyFolder));
    // Nothing of it was ever a change to the folder copied.
    assert!(!jobs.iter().any(|j| matches!(j, Job::Apply { .. })));
    done(s);
}

/// Each step carries where the server stood at the last answer, as the server said it, not as
/// the engine counted (a message put in the copy meanwhile would have a step tried again count
/// wrong); the next folder starts from nothing.
#[test]
fn each_step_carries_where_the_server_stood_at_the_last_answer() {
    let (mut s, id) = imap_session("copy-mark");
    s.run("folder.copy", &json!({"account": id, "folder": "Projects", "parent": "Clients"})).unwrap();
    let mark = |s: &mut Session| match s.take_jobs().as_slice() {
        [Job::CopyFolder { ask, mark, .. }] => (*ask, *mark),
        jobs => panic!("{jobs:?}"),
    };
    let (ask, first) = mark(&mut s);
    assert_eq!(first, CopyMark::default());
    // Made, nothing copied yet: the server's word kept.
    let made = CopyMark { held: 0, next: 1, source: 3, source_next: 4 };
    answer_at(&mut s, &id, ask, 0, 0, true, made);
    let (ask, second) = mark(&mut s);
    assert_eq!(second, made);
    // A message put in the copy by someone else meanwhile: it holds 4 after 2 copied.
    let after = CopyMark { held: 4, next: 6, source: 3, source_next: 4 };
    answer_at(&mut s, &id, ask, 2, 2, true, after);
    let (ask, third) = mark(&mut s);
    assert_eq!(third, after, "the server's count, not the engine's 2");
    answer_at(&mut s, &id, ask, 1, 3, false, CopyMark { held: 5, next: 7, source: 3, source_next: 4 });
    let (_, next_folder) = mark(&mut s);
    assert_eq!(next_folder, CopyMark::default(), "the folder in it starts from nothing");
    done(s);
}

#[test]
fn a_copy_is_refused_where_it_cant_go() {
    let (mut s, id) = imap_session("copy-refused");
    let copy =
        |s: &mut Session, folder: &str, parent: Option<&str>| s.run("folder.copy", &json!({"account": id, "folder": folder, "parent": parent}));
    assert!(matches!(copy(&mut s, "Projects", Some("Projects/2026")), Err(CmdError::Params(_))), "not into itself");
    assert!(matches!(copy(&mut s, "Projects", Some("Projects")), Err(CmdError::Params(_))), "nor into its own place");
    assert!(matches!(copy(&mut s, "Projects", None), Err(CmdError::Params(_))), "not beside a folder of its name");
    assert!(copy(&mut s, "INBOX", Some("Clients")).is_err(), "the special folders aren't copied");
    assert!(matches!(copy(&mut s, "Gone", Some("Clients")), Err(CmdError::Params(_))));
    assert!(matches!(copy(&mut s, "Projects", Some("Gone")), Err(CmdError::Params(_))));
    assert!(steps(&mut s).is_empty(), "nothing asked of the server");
    // One copy at a time in an account.
    copy(&mut s, "Projects/2026", Some("Clients")).unwrap();
    assert!(matches!(copy(&mut s, "Projects", Some("Clients")), Err(CmdError::Disabled(_))));
    // Past the bounds: too many messages, folders, levels.
    let a = s.accounts.iter_mut().find(|a| a.config.id == id).unwrap();
    a.folders.iter_mut().find(|f| f.path == "Clients").unwrap().total = 60_000;
    let refused = |s: &mut Session| s.run("folder.copy", &json!({"account": id, "folder": "Clients", "parent": "Projects"}));
    s.run("work.cancelAll", &json!({})).unwrap();
    assert!(matches!(refused(&mut s), Err(CmdError::Failed(m)) if m == "it holds more messages than one copy takes (50000)"), "the messages");
    let a = s.accounts.iter_mut().find(|a| a.config.id == id).unwrap();
    a.folders.iter_mut().find(|f| f.path == "Clients").unwrap().total = 0;
    let many: Vec<quatrelle_model::Folder> = (0..201)
        .map(|n| quatrelle_model::Folder {
            account: id.clone(),
            path: format!("Clients/F{n}"),
            delimiter: Some('/'),
            selectable: true,
            ..Default::default()
        })
        .collect();
    a.folders.extend(many);
    assert!(matches!(refused(&mut s), Err(CmdError::Failed(m)) if m == "it holds more folders than one copy takes (200)"), "the folders");
    let a = s.accounts.iter_mut().find(|a| a.config.id == id).unwrap();
    a.folders.retain(|f| !f.path.starts_with("Clients/F"));
    let deep = (1..=13).map(|n| format!("Clients/{}", vec!["L"; n].join("/")));
    let deep: Vec<quatrelle_model::Folder> = deep
        .map(|path| quatrelle_model::Folder { account: id.clone(), path, delimiter: Some('/'), selectable: true, ..Default::default() })
        .collect();
    a.folders.extend(deep);
    assert!(matches!(refused(&mut s), Err(CmdError::Failed(m)) if m == "its folders go deeper than one copy takes (12 levels)"), "the depth");
    // Servers that don't copy folders from here say so.
    for (graph, jmap, why) in [(true, false, "Microsoft 365"), (false, true, "JMAP")] {
        let a = s.accounts.iter_mut().find(|a| a.config.id == id).unwrap();
        a.config.graph = graph.then(|| "https://graph.microsoft.com".into());
        a.config.jmap = jmap.then(|| "https://jmap.studio.example".into());
        assert!(s.folder_copy_refused(&id).is_some_and(|w| w.contains(why)));
        assert!(matches!(copy(&mut s, "Projects", Some("Clients")), Err(CmdError::Disabled(_))));
    }
    done(s);
    // A mailbox kept on this computer: refused too.
    let mut sample = sample_session("copy-sample");
    assert!(sample.folder_copy_refused("sample").is_some());
    assert!(sample.run("folder.copy", &json!({"account": "sample", "folder": "Projects", "parent": "Archive"})).is_err());
    done(sample);
}

#[test]
fn a_copy_waits_for_its_account_and_goes_on_after_the_connection_dropped() {
    let (mut s, id) = imap_session("copy-lost");
    s.apply(Event::Status { account: id.clone(), status: SyncStatus::Offline });
    s.run("folder.copy", &json!({"account": id, "folder": "Projects", "parent": "Clients"})).unwrap();
    assert!(steps(&mut s).is_empty(), "offline: it waits");
    s.apply(Event::Status { account: id.clone(), status: SyncStatus::Online { at: NOW } });
    let (first, ..) = one_step(&mut s);
    answer(&mut s, &id, first, 3, 3, false);
    let (ask, ..) = one_step(&mut s);
    // The connection drops under it: nothing goes until the account is back, then the same
    // step, tried again, under a number of its own.
    failed(&mut s, &id, ask, true);
    assert!(steps(&mut s).is_empty());
    s.apply(Event::Status { account: id.clone(), status: SyncStatus::Online { at: NOW } });
    let (again_ask, from, _, after, expect, made, retry) = one_step(&mut s);
    assert_eq!((from.as_str(), after, expect, made, retry), ("Projects/2026", 0, 0, false, true), "tried again");
    assert_ne!(again_ask, ask);
    // The old step's answer, late, is let go of; the copy waits for the one out.
    answer(&mut s, &id, ask, 2, 5, false);
    assert!(s.work_lines().iter().any(|l| l.kind == crate::WorkKind::CopyFolder && l.done == Some(3)));
    // The account stopped (Work offline) with a step out: it goes again once back.
    s.apply(Event::Status { account: id.clone(), status: SyncStatus::Offline });
    s.apply(Event::Status { account: id.clone(), status: SyncStatus::Online { at: NOW } });
    let (ask, _, _, _, _, _, retry) = one_step(&mut s);
    assert!(retry, "sent again after the stop, tried again");
    // Lost again and again: it gives up, saying so, and nothing was taken from the folder.
    let mut ask = ask;
    for _ in 0..4 {
        failed(&mut s, &id, ask, true);
        s.apply(Event::Status { account: id.clone(), status: SyncStatus::Online { at: NOW } });
        ask = steps(&mut s).first().map(|st| st.0).expect("tried again");
    }
    failed(&mut s, &id, ask, true);
    assert!(s.notices.iter().any(|n| n.error && n.text.starts_with("Copying Projects stopped after 3 messages")), "{:?}", s.notices);
    assert!(s.take_jobs().iter().any(|j| matches!(j, Job::SyncAll { .. })));
    s.apply(Event::Status { account: id.clone(), status: SyncStatus::Online { at: NOW } });
    assert!(steps(&mut s).is_empty(), "stopped for good");
    done(s);
}

#[test]
fn a_refusal_stops_the_copy_and_cancel_all_stops_it_between_two_steps() {
    let (mut s, id) = imap_session("copy-stopped");
    s.run("folder.copy", &json!({"account": id, "folder": "Projects", "parent": "Clients"})).unwrap();
    let (ask, ..) = one_step(&mut s);
    failed(&mut s, &id, ask, false);
    assert!(s.notices.iter().any(|n| n.error && n.text.contains("stopped after 0 messages")), "{:?}", s.notices);
    assert!(s.work_lines().is_empty() || s.work_lines().iter().all(|l| l.kind != crate::WorkKind::CopyFolder));
    s.take_jobs();
    // Cancel all: the step out's answer is let go of, what was copied stays.
    s.run("folder.copy", &json!({"account": id, "folder": "Projects", "parent": "Clients"})).unwrap();
    let (ask, ..) = one_step(&mut s);
    let v = s.run("work.cancelAll", &json!({})).unwrap();
    assert!(v["cancelled"].as_array().unwrap().iter().any(|l| l["kind"] == "copyFolder"), "{v}");
    assert!(s.notices.iter().any(|n| n.text.starts_with("Copying Projects cancelled after 0 messages")), "{:?}", s.notices);
    answer(&mut s, &id, ask, 3, 3, false);
    let jobs = s.take_jobs();
    assert!(!jobs.iter().any(|j| matches!(j, Job::CopyFolder { .. })), "{jobs:?}");
    assert!(matches!(s.run("work.cancelAll", &json!({})), Err(CmdError::Disabled(_))), "nothing left to stop");
    done(s);
}

#[test]
fn an_exchange_copy_is_one_step_for_the_folder_and_every_folder_in_it() {
    let (mut s, id) = imap_session("copy-ews");
    s.accounts.iter_mut().find(|a| a.config.id == id).unwrap().config.ews = Some("https://mail.studio.example/EWS/Exchange.asmx".into());
    s.run("folder.copy", &json!({"account": id, "folder": "Projects", "parent": "Clients"})).unwrap();
    let jobs = s.take_jobs();
    let [Job::CopyFolder { ask, from, to, whole: true, .. }] = jobs.as_slice() else { panic!("{jobs:?}") };
    assert_eq!((from.as_str(), to.as_str()), ("Projects", "Clients/Projects"));
    answer(&mut s, &id, *ask, 0, 0, false);
    assert!(s.notices.iter().any(|n| n.text == "Projects copied"), "{:?}", s.notices);
    assert!(s.take_jobs().iter().any(|j| matches!(j, Job::SyncAll { .. })));
    done(s);
}
