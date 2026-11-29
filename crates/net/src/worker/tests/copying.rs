// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! A folder copied a step at a time on the fake servers: IMAP folder by folder and a batch at a
//! time (`UID COPY`), a step tried again counting what landed rather than copying it twice, a
//! folder of that name already there refused, a folder numbered anew stopping the copy;
//! Exchange all at once (`CopyFolder`), tried again without copying twice; the pool answering
//! for an account not connected. Nothing ever leaves the folder copied.

use std::sync::Mutex;

use quatrelle_model::{Security, ServerConfig};

use super::*;
use crate::fakes::fake_ews::{self, DOMAIN, Data, PASSWORD, USER};

/// A server with Plans (`plans` messages) holding 2026 (`sub`), and Clients, empty.
fn imap_server(plans: u32, sub: u32) -> (Arc<Mutex<crate::fake::State>>, u16) {
    let st = crate::fake::State::new();
    {
        let mut s = st.lock().unwrap();
        for (name, n) in [("Plans", plans), ("Plans/2026", sub), ("Clients", 0)] {
            let msgs = (1..=n)
                .map(|uid| crate::fake::Msg {
                    uid,
                    flags: vec!["\\Seen".into()],
                    raw: format!("Subject: Plan {uid}\r\nMessage-ID: <plan-{uid}@studio.example>\r\n\r\nAbout plan {uid}.\r\n").into_bytes(),
                    modseq: 1,
                    received: crate::fake::RECEIVED,
                })
                .collect();
            s.boxes.push(crate::fake::Mailbox { name: name.into(), attr: "", validity: 700, uid_next: n + 1, msgs, expunged: Vec::new() });
        }
    }
    let port = crate::fake::serve_tcp(&st);
    (st, port)
}

fn imap_worker(port: u16, store: &Store, pool: &Pool) -> Worker {
    let acc = AccountConfig {
        id: "a1".into(),
        email: "me@studio.example".into(),
        username: "me@studio.example".into(),
        imap: ServerConfig { host: "127.0.0.1".into(), port, security: Security::None },
        ..Default::default()
    };
    Worker::new(acc, Auth::shared("pw"), store.clone(), pool.sink.clone(), SyncOptions::default())
}

/// What a step answered: (copied, last, validity, made, more, error, lost).
type Answer = (u32, u32, u32, bool, bool, Option<String>, bool);

/// One step handed to the worker, and its answer.
#[allow(clippy::too_many_arguments)]
fn step(w: &mut Worker, pool: &Pool, from: &str, to: &str, after: u32, validity: u32, expect: u32, made: bool, retry: bool, whole: bool) -> Answer {
    let account = w.acc.id.clone();
    w.handle(Job::CopyFolder { account, ask: 9, from: from.into(), to: to.into(), after, validity, expect, made, retry, whole, messages: true });
    pool.poll()
        .into_iter()
        .find_map(|e| match e {
            Event::FolderCopied { ask: 9, copied, last, validity, made, more, error, lost, .. } => {
                Some((copied, last, validity, made, more, error, lost))
            }
            _ => None,
        })
        .expect("every step is answered")
}

fn count(st: &Arc<Mutex<crate::fake::State>>, name: &str) -> Option<usize> {
    st.lock().unwrap().mailbox(name).map(|b| b.msgs.len())
}

/// Nothing changed in the folder copied: its messages, and no command that changes one.
fn untouched(st: &Arc<Mutex<crate::fake::State>>, name: &str, n: usize) {
    let mut s = st.lock().unwrap();
    let b = s.mailbox(name).unwrap();
    assert_eq!(b.msgs.len(), n, "{name} keeps every message");
    assert!(b.msgs.iter().all(|m| m.flags == ["\\Seen"]), "{name}: no flag set on any");
    for verb in ["STORE", "EXPUNGE", "MOVE", "DELETE", "RENAME"] {
        assert!(!s.log.iter().any(|c| c.split_whitespace().any(|w| w.eq_ignore_ascii_case(verb))), "{verb} sent: {:?}", s.log);
    }
}

#[test]
fn a_folder_is_copied_a_batch_at_a_time_and_nothing_leaves_it() {
    let (st, port) = imap_server(1200, 3);
    let store = crate::fake::store("copy-imap-batches");
    let pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    let mut w = imap_worker(port, &store, &pool);
    // Its first step makes the copy's folder and copies a batch; the folders are listed again.
    let a = step(&mut w, &pool, "Plans", "Clients/Plans", 0, 0, 0, false, false, false);
    assert_eq!(a, (500, 500, 700, true, true, None, false));
    assert!(w.folders.iter().any(|f| f.path == "Clients/Plans"), "listed again once made");
    let a = step(&mut w, &pool, "Plans", "Clients/Plans", 500, 700, 500, true, false, false);
    assert_eq!(a, (500, 1000, 700, true, true, None, false));
    let a = step(&mut w, &pool, "Plans", "Clients/Plans", 1000, 700, 1000, true, false, false);
    assert_eq!(a, (200, 1200, 700, true, false, None, false));
    assert_eq!(count(&st, "Clients/Plans"), Some(1200));
    // The folder in it next, its copy made inside the first one's.
    let a = step(&mut w, &pool, "Plans/2026", "Clients/Plans/2026", 0, 0, 0, false, false, false);
    assert_eq!(a, (3, 3, 700, true, false, None, false));
    assert_eq!(count(&st, "Clients/Plans/2026"), Some(3));
    untouched(&st, "Plans", 1200);
    untouched(&st, "Plans/2026", 3);
    let _ = std::fs::remove_dir_all(store.root());
}

/// A step's answer lost with the connection: tried again, the batch that landed is counted and
/// not copied twice; one that didn't land is copied then.
#[test]
fn a_step_tried_again_counts_the_batch_that_landed_once() {
    let (st, port) = imap_server(700, 0);
    let store = crate::fake::store("copy-imap-retry");
    let pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    let mut w = imap_worker(port, &store, &pool);
    let a = step(&mut w, &pool, "Plans", "Clients/Plans", 0, 0, 0, false, false, false);
    assert_eq!(a.0, 500);
    // The same step again, its copy's folder there already: what landed counted, nothing copied.
    let a = step(&mut w, &pool, "Plans", "Clients/Plans", 0, 0, 0, false, true, false);
    assert_eq!(a, (500, 500, 700, true, true, None, false));
    assert_eq!(count(&st, "Clients/Plans"), Some(500), "not copied twice");
    // The next step lost before it landed: tried again, it's copied, once.
    let a = step(&mut w, &pool, "Plans", "Clients/Plans", 500, 700, 500, true, true, false);
    assert_eq!(a, (200, 700, 700, true, false, None, false));
    assert_eq!(count(&st, "Clients/Plans"), Some(700));
    untouched(&st, "Plans", 700);
    let _ = std::fs::remove_dir_all(store.root());
}

/// A folder of that name there already (not this copy's), a folder numbered anew, a copy's
/// folder gone: refused, not taken for a lost connection, nothing copied.
#[test]
fn a_step_is_refused_where_the_copy_cant_go_on() {
    let (st, port) = imap_server(5, 0);
    let store = crate::fake::store("copy-imap-refused");
    let pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    let mut w = imap_worker(port, &store, &pool);
    let (copied, .., error, lost) = step(&mut w, &pool, "Plans", "Clients", 0, 0, 0, false, false, false);
    assert!(copied == 0 && !lost && error.as_deref().is_some_and(|e| e.contains("already a folder")), "{error:?}");
    assert_eq!(count(&st, "Clients"), Some(0));
    let (.., error, lost) = step(&mut w, &pool, "Plans", "Clients/Plans", 0, 0, 0, false, false, false);
    assert!(error.is_none() && !lost);
    let (copied, .., error, lost) = step(&mut w, &pool, "Plans", "Clients/Plans", 5, 999, 5, true, false, false);
    assert!(copied == 0 && !lost && error.as_deref().is_some_and(|e| e.contains("numbered anew")), "{error:?}");
    let (copied, .., error, _) = step(&mut w, &pool, "Plans", "Clients/Gone", 0, 700, 0, true, false, false);
    assert!(copied == 0 && error.as_deref().is_some_and(|e| e.contains("gone")), "{error:?}");
    // A folder that only holds folders: its copy made, nothing copied.
    w.handle(Job::CopyFolder {
        account: "a1".into(),
        ask: 4,
        from: "Plans".into(),
        to: "Clients/Empty".into(),
        after: 0,
        validity: 0,
        expect: 0,
        made: false,
        retry: false,
        whole: false,
        messages: false,
    });
    assert!(pool.poll().iter().any(|e| matches!(e, Event::FolderCopied { ask: 4, copied: 0, made: true, error: None, .. })));
    assert_eq!(count(&st, "Clients/Empty"), Some(0));
    untouched(&st, "Plans", 5);
    let _ = std::fs::remove_dir_all(store.root());
}

/// Exchange copies the folder and every folder in it at once; tried again after a lost answer,
/// the folders listed say it was made, and it isn't copied twice.
#[test]
fn exchange_copies_a_folder_and_its_folders_at_once() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    d.deliver(&inbox, b"Subject: Hello\r\n\r\nHi.\r\n", false, "2026-10-19T08:00:00Z");
    let plans = d.folder("Plans", None, None, "IPF.Note");
    d.deliver(&plans, b"Subject: Plan 1\r\n\r\nOne.\r\n", false, "2026-10-19T08:10:00Z");
    d.deliver(&plans, b"Subject: Plan 2\r\n\r\nTwo.\r\n", true, "2026-10-19T08:20:00Z");
    let year = d.folder("2026", Some(&plans), None, "IPF.Note");
    d.deliver(&year, b"Subject: Plan 3\r\n\r\nThree.\r\n", false, "2026-10-19T08:30:00Z");
    d.folder("Clients", None, None, "IPF.Note");
    let server = fake_ews::serve(d);
    let store = crate::fake::store("copy-ews");
    let pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    let acc = AccountConfig {
        id: "a1".into(),
        email: "riley@contoso.example".into(),
        username: format!("{DOMAIN}\\{USER}"),
        ews: Some(server.url.clone()),
        ..Default::default()
    };
    let mut w = Worker::new(acc, Auth::shared(PASSWORD), store.clone(), pool.sink.clone(), SyncOptions::default());
    w.connect().unwrap();
    assert!(w.relist());
    let a = step(&mut w, &pool, "Plans", "Clients/Plans", 0, 0, 0, false, false, true);
    assert_eq!((a.3, a.5.as_deref(), a.6), (true, None, false), "{a:?}");
    assert!(w.folders.iter().any(|f| f.path == "Clients/Plans") && w.folders.iter().any(|f| f.path == "Clients/Plans/2026"), "listed again");
    let items_in = |name: &str, parent: Option<&str>| {
        let d = server.data.lock().unwrap();
        let ids: Vec<String> = d
            .folders
            .iter()
            .filter(|f| f.name == name && parent.is_none_or(|p| d.folders.iter().any(|x| x.id == f.parent && x.name == p)))
            .map(|f| f.id.clone())
            .collect();
        ids.iter().map(|id| d.items.iter().filter(|i| i.folder == *id).count()).collect::<Vec<_>>()
    };
    assert_eq!(items_in("Plans", None), [2, 2], "the folder and its copy, each with its two messages");
    assert_eq!(items_in("2026", Some("Plans")), [1, 1]);
    // Tried again: made already, not copied again.
    let a = step(&mut w, &pool, "Plans", "Clients/Plans", 0, 0, 0, false, true, true);
    assert_eq!((a.3, a.5.as_deref()), (true, None));
    assert_eq!(items_in("Plans", None).len(), 2, "one copy only");
    let _ = std::fs::remove_dir_all(store.root());
}

/// The pool answers a step for an account not connected: the copy waits for it.
#[test]
fn the_pool_answers_a_step_for_an_account_not_connected() {
    let store = crate::fake::store("copy-offline");
    let mut pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    pool.submit(Job::CopyFolder {
        account: "a1".into(),
        ask: 3,
        from: "Plans".into(),
        to: "Clients/Plans".into(),
        after: 40,
        validity: 7,
        expect: 40,
        made: true,
        retry: false,
        whole: false,
        messages: true,
    });
    let e = pool.wait(std::time::Duration::from_secs(5));
    assert!(matches!(e, Some(Event::FolderCopied { ask: 3, last: 40, lost: true, error: Some(_), .. })), "{e:?}");
    let _ = std::fs::remove_dir_all(store.root());
}
