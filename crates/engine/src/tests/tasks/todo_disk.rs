// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! Engine tests: the To-Do List read from the cache on disk, off the interface thread, bounded,
//! and read again when a sync or the memory cache changes what it holds.

use super::*;

/// A message flagged in a folder not opened this session — its list is only in the cache on
/// disk — is in the To-Do List and its reminder rings: the list and the reminders read the
/// cache on disk too, not just what is in memory.
/// The look through the disk cache is bounded and comes to every folder in time: the folders
/// are read off the interface thread (one `todo()` call does no disk read itself), only the
/// flagged or reminded messages are kept, and every folder is come to.
#[test]
fn the_disk_look_is_bounded_and_comes_to_every_folder_in_time() {
    let mut s = sample_session("todo-scan");
    // Six folders on disk only, each with one flagged message and a hundred plain ones, none
    // in the memory cache.
    for i in 0..6u32 {
        let path = format!("Disk-{i}");
        s.accounts[0].folders.push(quatrelle_model::Folder { account: "sample".into(), path: path.clone(), selectable: true, ..Default::default() });
        let mut st = quatrelle_store::FolderState { validity: 1, ..Default::default() };
        st.messages.push(Summary {
            key: MessageKey { account: "sample".into(), folder: path.clone(), validity: 1, uid: 100 + i },
            subject: format!("Disk {i}"),
            flags: quatrelle_model::Flags { flagged: true, ..Default::default() },
            ..Default::default()
        });
        for u in 0..100u32 {
            st.messages.push(Summary {
                key: MessageKey { account: "sample".into(), folder: path.clone(), validity: 1, uid: 1_000 + u },
                subject: format!("Plain {i}-{u}"),
                ..Default::default()
            });
        }
        s.store.as_ref().unwrap().save_folder("sample", &path, &st).unwrap();
    }
    s.store.as_ref().unwrap().save_folders("sample", &s.accounts[0].folders).unwrap();
    for i in 0..6 {
        let path = format!("Disk-{i}");
        let k = ("sample".to_string(), path);
        s.cache.remove(&k);
        s.cache_order.retain(|o| *o != k);
    }

    // One call starts the background read but does no disk read itself.
    s.todo("", false);
    assert!(s.disk_scan_running(), "the background read is running");
    s.wait_disk_scan();
    // Everything is come to in time, and only the flagged messages are kept.
    let all = s.todo("", false);
    assert_eq!(all.iter().filter(|r| r.subject().starts_with("Disk ")).count(), 6, "every disk folder is come to in time");
    {
        let g = s.disk_lists.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(g.done.len(), g.folders.len(), "every folder read once, then left alone");
        let kept: usize = g.map.values().map(|v| v.len()).sum();
        assert_eq!(kept, 6, "only the flagged messages are kept, not the 600 plain ones");
    }
    done(s);
}

/// A folder a sync event touched is read again from the disk cache, off the interface thread:
/// a flagged message that appears in it on disk shows in the To-Do List after the event. Before
/// the invalidation, the list read once stayed until the restart.
#[test]
fn a_folder_a_sync_touched_is_read_again_from_disk() {
    let mut s = sample_session("todo-disk-refresh");
    s.cache_limit = 1_000_000; // keep the disk lists: only a re-read can bring the change in
    let today = quatrelle_model::dates::today(&s.clock);
    let folder = quatrelle_model::Folder { account: "sample".into(), path: "Projects".into(), selectable: true, ..Default::default() };
    s.accounts[0].folders.push(folder);
    s.store.as_ref().unwrap().save_folders("sample", &s.accounts[0].folders).unwrap();
    let flagged = |uid: u32, subject: &str| Summary {
        key: MessageKey { account: "sample".into(), folder: "Projects".into(), validity: 1, uid },
        message_id: format!("{subject}@x"),
        subject: subject.into(),
        flags: quatrelle_model::Flags {
            flagged: true,
            follow_up: quatrelle_model::FollowUp { due: today.saturating_mul(86_400), ..Default::default() },
            ..Default::default()
        },
        ..Default::default()
    };
    let mut st = quatrelle_store::FolderState { validity: 1, ..Default::default() };
    st.messages.push(flagged(1, "First"));
    s.store.as_ref().unwrap().save_folder("sample", "Projects", &st).unwrap();
    s.cache.remove(&("sample".to_string(), "Projects".to_string()));
    s.cache_order.retain(|k| *k != ("sample".to_string(), "Projects".to_string()));

    // It shows, read from the disk cache in the background.
    let mut found = false;
    for _ in 0..100 {
        if s.todo("", false).iter().any(|r| r.subject() == "First") {
            found = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(found, "the flagged message on disk shows: {:?}", s.todo("", false).iter().map(|r| r.subject().to_string()).collect::<Vec<_>>());

    // The sync changes the folder on disk (another flagged message there), then says so.
    st.messages.push(flagged(2, "Second"));
    s.store.as_ref().unwrap().save_folder("sample", "Projects", &st).unwrap();
    s.apply(quatrelle_model::Event::FolderChanged { account: "sample".into(), folder: "Projects".into() });

    // The list is refreshed from the disk: the new one shows too.
    let mut found = false;
    for _ in 0..100 {
        s.wait_disk_scan();
        if s.todo("", false).iter().any(|r| r.subject() == "Second") {
            found = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(found, "the folder a sync touched is read again: {:?}", s.todo("", false).iter().map(|r| r.subject().to_string()).collect::<Vec<_>>());
    done(s);
}

/// A row of the To-Do List whose message is only in the disk cache (a folder never opened this
/// session) can be flagged and edited by its key: `message_by_id` reads the disk-read lists too.
#[test]
fn a_disk_only_row_is_edited_by_its_key() {
    let mut s = sample_session("todo-key-disk");
    let today = quatrelle_model::dates::today(&s.clock);
    let folder = quatrelle_model::Folder { account: "sample".into(), path: "Projects".into(), selectable: true, ..Default::default() };
    s.accounts[0].folders.push(folder);
    s.store.as_ref().unwrap().save_folders("sample", &s.accounts[0].folders).unwrap();
    let mut st = quatrelle_store::FolderState { validity: 1, ..Default::default() };
    st.messages.push(Summary {
        key: MessageKey { account: "sample".into(), folder: "Projects".into(), validity: 1, uid: 77 },
        message_id: "disk-only@x".into(),
        subject: "On disk only".into(),
        flags: quatrelle_model::Flags {
            flagged: true,
            follow_up: quatrelle_model::FollowUp { due: today.saturating_mul(86_400), ..Default::default() },
            ..Default::default()
        },
        ..Default::default()
    });
    s.store.as_ref().unwrap().save_folder("sample", "Projects", &st).unwrap();
    s.cache.remove(&("sample".to_string(), "Projects".to_string()));
    s.cache_order.retain(|k| *k != ("sample".to_string(), "Projects".to_string()));
    s.todo("", false);
    s.wait_disk_scan();

    let key = MessageKey { account: "sample".into(), folder: "Projects".into(), validity: 1, uid: 77 };
    let id = key.to_id();
    assert!(s.message_by_id(&id).is_some(), "the disk-read lists are searched too");
    let r = s.run("mail.flag", &serde_json::json!({ "key": id, "due": "none" }));
    assert!(r.is_ok(), "mail.flag by the key of a disk-only row: {r:?}");
    done(s);
}

/// The To-Do List leaves Junk and Trash out, as the reminders do: a flagged message there
/// never rings, so it isn't listed either.
#[test]
fn junk_and_trash_are_not_in_the_todo_list() {
    let mut s = sample_session("todo-junk");
    for (path, role) in [("Junk Email", quatrelle_model::FolderRole::Junk), ("Trash", quatrelle_model::FolderRole::Trash)] {
        s.accounts[0].folders.push(quatrelle_model::Folder {
            account: "sample".into(),
            path: path.into(),
            role,
            selectable: true,
            ..Default::default()
        });
    }
    s.mail_stamp = s.mail_stamp.wrapping_add(1); // as the Folders event that brought them does
    for path in ["Junk Email", "Trash"] {
        let mut m: Summary = (*s.list[0]).clone();
        m.key.folder = path.into();
        m.flags.flagged = true;
        let st = quatrelle_store::FolderState { validity: 1, messages: vec![std::sync::Arc::new(m)], ..Default::default() };
        s.cache.insert(("sample".into(), path.into()), st);
    }
    let list = s.todo("", false);
    assert!(list.iter().all(|r| r.mail().is_none_or(|m| m.key.folder != "Junk Email" && m.key.folder != "Trash")), "no Junk or Trash row: {list:?}");
    done(s);
}

/// A folder let go of by the cache in memory (it was past the limit) stays in the To-Do List:
/// it was counted as read, so it is read again from the disk.
#[test]
fn a_folder_the_memory_cache_lets_go_of_stays_in_the_todo_list() {
    let mut s = sample_session("todo-evicted");
    let folder = quatrelle_model::Folder { account: "sample".into(), path: "Projects".into(), selectable: true, ..Default::default() };
    s.accounts[0].folders.push(folder);
    s.store.as_ref().unwrap().save_folders("sample", &s.accounts[0].folders).unwrap();
    let mut st: quatrelle_store::FolderState<std::sync::Arc<Summary>> = quatrelle_store::FolderState { validity: 1, ..Default::default() };
    st.messages.push(std::sync::Arc::new(Summary {
        key: MessageKey { account: "sample".into(), folder: "Projects".into(), validity: 1, uid: 9 },
        message_id: "evicted@x".into(),
        subject: "Evicted but followed".into(),
        flags: quatrelle_model::Flags { flagged: true, ..Default::default() },
        ..Default::default()
    }));
    let mut disk = quatrelle_store::FolderState { validity: 1, ..Default::default() };
    disk.messages.extend(st.messages.iter().map(|m| (**m).clone()));
    s.store.as_ref().unwrap().save_folder("sample", "Projects", &disk).unwrap();
    let k = ("sample".to_string(), "Projects".to_string());
    s.cache.insert(k.clone(), st);
    s.cache_order.push(k.clone());
    s.wait_disk_scan();
    assert!(s.todo("", false).iter().any(|r| r.subject() == "Evicted but followed"), "listed from memory");

    s.set_cache_limit(0);
    assert!(!s.cache.contains_key(&k), "the folder was let go of");
    let mut found = false;
    for _ in 0..100 {
        s.wait_disk_scan();
        if s.todo("", false).iter().any(|r| r.subject() == "Evicted but followed") {
            found = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(found, "read again from the disk: {:?}", s.todo("", false).iter().map(|r| r.subject().to_string()).collect::<Vec<_>>());
    done(s);
}

/// The To-Do stamp moves when both of its counters do, whatever their parity.
#[test]
fn the_todo_stamp_moves_when_both_counters_move_together() {
    let mut s = sample_session("todo-stamp");
    s.mail_stamp = 0;
    s.disk_lists.lock().unwrap_or_else(|e| e.into_inner()).stamp = 0;
    let before = s.todo_stamp();
    s.mail_stamp = 1;
    s.disk_lists.lock().unwrap_or_else(|e| e.into_inner()).stamp = 1;
    assert_ne!(s.todo_stamp(), before, "one change on each side is a change");
    done(s);
}
