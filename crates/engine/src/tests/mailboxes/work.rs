// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! Engine tests: Send / Receive's work, account by account: Download all, Show progress listing
//! what goes on (`work.list`), and Cancel all stopping only what stops with nothing lost.

use super::*;

/// Outlook's "Download all" brings every message not on this computer yet, a batch at a time:
/// each answer asks for the next, a message already kept isn't asked for again, and when the
/// last one arrives it says so and stops.
#[test]
fn download_all_brings_every_message_a_batch_at_a_time() {
    let store = temp("download-all");
    store.save_accounts(&[quatrelle_model::AccountConfig { id: "a1".into(), email: "me@studio.example".into(), ..Default::default() }]).unwrap();
    store
        .save_folders(
            "a1",
            &[quatrelle_model::Folder {
                account: "a1".into(),
                path: "INBOX".into(),
                role: FolderRole::Inbox,
                selectable: true,
                ..Default::default()
            }],
        )
        .unwrap();
    let mut st = store.load_folder("a1", "INBOX").unwrap();
    // The keys are rebuilt with the folder's validity when it's read back, so set it first.
    st.validity = 1;
    for uid in 1..=50u32 {
        let key = quatrelle_model::MessageKey { account: "a1".into(), folder: "INBOX".into(), validity: 1, uid };
        st.messages.push(quatrelle_model::Summary { key, subject: format!("Report {uid}"), ..Default::default() });
    }
    // The first one is already here, so it isn't asked for again.
    let kept = st.messages[0].key.clone();
    store.write_body(&kept, b"From: a@x.example\r\nSubject: kept\r\n\r\nbody\r\n").unwrap();
    store.save_folder("a1", "INBOX", &st).unwrap();
    let mut s = Session::open(Some(store.clone()), quatrelle_model::dates::Clock::new(NOW, 0));
    s.take_jobs();
    // The folder's keys get its validity back when it's read (a renamed cache stays consistent).
    assert!(store.has_body(&s.folder_state("a1", "INBOX").messages[0].key), "the kept body is found under the key the engine sees");
    let v = s.run("account.downloadAll", &json!({})).unwrap();
    assert_eq!(v["total"], 49, "one of fifty is already on this computer: {v}");
    let asked = |jobs: Vec<quatrelle_model::Job>| -> Vec<quatrelle_model::MessageKey> {
        jobs.into_iter().filter_map(|j| if let quatrelle_model::Job::FetchBody { key } = j { Some(key) } else { None }).collect()
    };
    let first = asked(s.take_jobs());
    assert!(!first.is_empty() && first.len() < 49, "a batch, not the whole mailbox at once: {}", first.len());
    assert!(!first.contains(&kept), "a kept message isn't downloaded again");
    // Each answer asks for the next; when the last arrives, it says so and stops.
    let mut batch = first;
    let mut rounds = 0;
    loop {
        for key in &batch {
            s.apply(Event::Body { key: key.clone(), raw: b"From: a@x.example\r\nSubject: x\r\n\r\nbody\r\n".to_vec() });
        }
        if s.download_progress().is_none() {
            break;
        }
        batch = asked(s.take_jobs());
        assert!(!batch.is_empty(), "progress says there is more, so more is asked for");
        rounds += 1;
        assert!(rounds < 100, "it must finish");
    }
    assert!(s.notices.iter().any(|n| n.text.contains("49 messages downloaded")), "{:?}", s.notices);
    let _ = std::fs::remove_dir_all(store.root());
}

/// Download all on an Exchange folder whose mail is past what's kept here (read on the server,
/// "more on the server"): what stays there is counted and said, never "every message is already on
/// this computer"; with some listed and still to download, both are said.
#[test]
fn download_all_says_what_stays_on_the_server() {
    let store = temp("download-all-on-server");
    let mut s = Session::open(Some(store.clone()), quatrelle_model::dates::Clock::new(NOW, 0));
    let id = s
        .run("account.add", &json!({"email": "zoe@contoso.example", "password": "pw", "ews": "https://mail.contoso.example/EWS/Exchange.asmx"}))
        .unwrap()["account"]
        .as_str()
        .unwrap()
        .to_string();
    let folder = |total: u32| quatrelle_model::Folder { account: id.clone(), path: "Old".into(), selectable: true, total, ..Default::default() };
    s.apply(Event::Folders { account: id.clone(), folders: vec![folder(300)] });
    s.take_jobs();
    let v = s.run("account.downloadAll", &json!({"account": id})).unwrap();
    assert_eq!((v["total"].as_u64(), v["onServer"].as_u64()), (Some(0), Some(300)), "{v}");
    assert!(!s.notices.iter().any(|n| n.text == "Every message is already on this computer"), "{:?}", s.notices);
    assert!(
        s.notices.iter().any(|n| n.text.starts_with("Every message kept on this computer is here: 300 more stay on the server")),
        "{:?}",
        s.notices
    );
    // Ten of 310 listed here, without their text: those come, the 300 others are said to stay.
    let mut st = store.load_folder(&id, "Old").unwrap();
    st.validity = 1;
    for uid in 1..=10u32 {
        let key = quatrelle_model::MessageKey { account: id.clone(), folder: "Old".into(), validity: 1, uid };
        st.messages.push(quatrelle_model::Summary { key, subject: format!("Report {uid}"), ..Default::default() });
    }
    store.save_folder(&id, "Old", &st).unwrap();
    s.apply(Event::Folders { account: id.clone(), folders: vec![folder(310)] });
    s.apply(Event::FolderChanged { account: id.clone(), folder: "Old".into() });
    let v = s.run("account.downloadAll", &json!({"account": id})).unwrap();
    assert_eq!((v["total"].as_u64(), v["onServer"].as_u64()), (Some(10), Some(300)), "{v}");
    assert!(s.notices.iter().any(|n| n.text == "Downloading 10 messages… 300 more stay on the server, past what's kept"), "{:?}", s.notices);
    assert_eq!(s.take_jobs().iter().filter(|j| matches!(j, Job::FetchBody { .. })).count(), 10);
    let _ = std::fs::remove_dir_all(store.root());
}

/// Show progress lists what goes on, account by account, and Cancel all stops only what stops
/// with nothing lost: Download all and an import, each saying so; a sync and the changes
/// waiting for the server stay, saying why.
#[test]
fn show_progress_lists_the_work_and_cancel_all_stops_only_what_stops_with_nothing_lost() {
    let store = temp("work-progress");
    let mut s = Session::open(Some(store.clone()), quatrelle_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "zoe@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let inbox =
        quatrelle_model::Folder { account: id.clone(), path: "INBOX".into(), role: FolderRole::Inbox, selectable: true, ..Default::default() };
    s.apply(Event::Folders { account: id.clone(), folders: vec![inbox] });
    let mut st = store.load_folder(&id, "INBOX").unwrap();
    st.validity = 1;
    for uid in 1..=40u32 {
        let key = quatrelle_model::MessageKey { account: id.clone(), folder: "INBOX".into(), validity: 1, uid };
        st.messages.push(quatrelle_model::Summary { key, subject: format!("Report {uid}"), ..Default::default() });
    }
    store.save_folder(&id, "INBOX", &st).unwrap();
    s.apply(Event::FolderChanged { account: id.clone(), folder: "INBOX".into() });
    assert_eq!(s.work_lines().first().map(|l| l.kind), Some(crate::WorkKind::Connecting), "added, it connects");
    s.apply(Event::Status { account: id.clone(), status: SyncStatus::Online { at: NOW } });
    assert!(s.work_lines().is_empty(), "nothing going on yet: {:?}", s.work_lines());
    assert!(matches!(s.run("work.cancelAll", &json!({})), Err(CmdError::Disabled(_))), "nothing to stop");
    // A folder being read, a change waiting for the server, Download all, an import.
    s.apply(Event::Status { account: id.clone(), status: SyncStatus::Syncing { folder: "INBOX".into() } });
    let key = quatrelle_model::MessageKey { account: id.clone(), folder: "INBOX".into(), validity: 1, uid: 1 };
    store.add_op(&id, Op::SetFlag { keys: vec![key], flag: Flag::Seen, on: true, all: false }).unwrap();
    s.run("account.downloadAll", &json!({"account": id})).unwrap();
    s.importing.insert(id.clone(), crate::ImportState { folder: "Inbox".into(), done: 5, total: Some(9), ..Default::default() });
    s.take_jobs();
    let listed = s.run("work.list", &json!({})).unwrap();
    let kinds: Vec<&str> = listed["work"].as_array().unwrap().iter().filter_map(|l| l["kind"].as_str()).collect();
    assert_eq!(kinds, ["sync", "changes", "import", "download"], "{listed}");
    let line = |kind: &str| listed["work"].as_array().unwrap().iter().find(|l| l["kind"] == kind).cloned().unwrap();
    assert_eq!((line("download")["done"].as_u64(), line("download")["total"].as_u64()), (Some(0), Some(40)));
    assert_eq!((line("download")["account"].as_str(), line("sync")["what"].as_str()), (Some(id.as_str()), Some("INBOX")));
    assert_eq!((line("changes")["done"].as_u64(), line("changes")["cancel"].as_str()), (Some(1), Some("never")));
    assert_eq!(line("sync")["cancel"], "cannot");
    assert_eq!(line("import")["cancel"], "yes");
    // Cancel all: Download all and the import stop, each saying so; the rest stays.
    let v = s.run("work.cancelAll", &json!({})).unwrap();
    let names = |k: &str| -> Vec<String> { v[k].as_array().unwrap().iter().filter_map(|l| l["kind"].as_str().map(str::to_string)).collect() };
    assert_eq!((names("cancelled"), names("kept")), (vec!["import".to_string(), "download".into()], vec!["sync".to_string(), "changes".into()]));
    assert!(s.download_progress().is_none());
    assert!(s.notices.iter().any(|n| n.text == "Download all cancelled: 0 of 40 messages came"), "{:?}", s.notices);
    assert!(s.import_of(&id).is_some_and(|i| i.stopping), "the import stops at its next message");
    assert!(s.take_jobs().contains(&Job::StopImport { account: id.clone() }));
    let after: Vec<crate::WorkKind> = s.work_lines().iter().map(|l| l.kind).collect();
    assert_eq!(after, [crate::WorkKind::Sync, crate::WorkKind::Changes], "a sync and the changes waiting are never stopped");
    assert_eq!(store.load_ops(&id).unwrap().len(), 1, "the change waiting is still there");
    assert!(matches!(s.run("work.cancelAll", &json!({})), Err(CmdError::Disabled(_))));
    // Answers to the downloads asked before still land, and ask for nothing more.
    let k2 = quatrelle_model::MessageKey { account: id.clone(), folder: "INBOX".into(), validity: 1, uid: 2 };
    s.apply(Event::Body { key: k2, raw: b"From: a@studio.example\r\nSubject: x\r\n\r\nbody\r\n".to_vec() });
    assert!(!s.take_jobs().iter().any(|j| matches!(j, Job::FetchBody { .. })));
    let _ = std::fs::remove_dir_all(store.root());
}

/// A search of the servers is cancelled with what it found so far kept.
#[test]
fn cancel_all_stops_the_servers_search_keeping_what_it_found() {
    let mut s = sample_session("work-search");
    s.server_search = Some(crate::ServerSearch { id: 3, query: "budget".into(), pending: 2, found: Default::default(), errors: Vec::new() });
    let lines = s.work_lines();
    assert!(lines.iter().any(|l| l.kind == crate::WorkKind::ServerSearch && l.what == "budget" && l.account.is_none()), "{lines:?}");
    s.run("work.cancelAll", &json!({})).unwrap();
    assert_eq!(s.take_jobs(), vec![Job::StopSearch]);
    assert!(s.server_search.as_ref().is_some_and(|ss| ss.pending == 0 && ss.query == "budget"), "what it found stays");
    assert!(s.notices.iter().any(|n| n.text == "The search of the servers was cancelled"));
    done(s);
}
