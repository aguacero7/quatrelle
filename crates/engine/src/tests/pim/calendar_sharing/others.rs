// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Engine tests: someone else's Contacts and Tasks opened from an Exchange account by their
//! address — read-only, read with the next sync, their tasks kept apart where no task command
//! finds them — and closed.

use quatrelle_model::job::Job;
use quatrelle_model::pim::{DavSync, StoredCard, StoredTask, Task, shared_book_id, shared_tasks_id};
use quatrelle_model::vcard::Card;

use super::*;

fn exchange(name: &str) -> (Session, String) {
    let mut s = Session::open(Some(temp(name)), quatrelle_model::dates::Clock::new(NOW, 0));
    let id = s
        .run("account.add", &json!({"email": "zoe@contoso.example", "password": "pw", "ews": "https://mail.contoso.example/EWS/Exchange.asmx"}))
        .unwrap()["account"]
        .as_str()
        .unwrap()
        .to_string();
    s.take_jobs();
    (s, id)
}

#[test]
fn someone_elses_contacts_open_read_only_and_close() {
    let (mut s, id) = exchange("others-contacts");
    for bad in ["", "not an address", "zoe@contoso.example", "a@x.example, b@x.example"] {
        assert!(s.run("contacts.openShared", &json!({"email": bad})).is_err(), "{bad}");
    }
    s.run("contacts.openShared", &json!({"email": " Ana@Contoso.example "})).unwrap();
    assert!(s.take_jobs().iter().any(|j| matches!(j, Job::SyncDav { .. })), "read at the next sync, now");
    let book = shared_book_id("ana@contoso.example");
    let p = s.pim.get(&id).unwrap();
    assert_eq!(p.shared_books, ["ana@contoso.example"]);
    assert!(p.books.iter().any(|b| b.id == book && b.read_only), "listed at once, read-only");
    // The sync brings their contacts: none of them can be changed from here.
    let card = Card { uid: "AC1".into(), name: "Ana's client".into(), ..Default::default() };
    let mut sync = DavSync { checked: NOW, books: Some(p.books.clone()), synced_books: vec![book.clone()], ..Default::default() };
    sync.cards.push(StoredCard { book: book.clone(), href: "contact:AC1".into(), etag: "k".into(), card, dirty: false });
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(sync.clone()) });
    assert!(s.person_read_only("AC1"));
    assert!(s.run("contact.delete", &json!({"uid": "AC1"})).is_err());
    // Closed: gone, and a sync already on its way doesn't bring them back.
    s.run("contacts.closeShared", &json!({"email": "ana@contoso.example"})).unwrap();
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(sync) });
    let p = s.pim.get(&id).unwrap();
    assert!(p.shared_books.is_empty() && !p.books.iter().any(|b| b.id == book) && !p.cards.iter().any(|c| c.book == book));
    assert!(s.run("contacts.closeShared", &json!({"email": "ana@contoso.example"})).is_err());
    done(s);
}

#[test]
fn someone_elses_tasks_are_listed_apart_and_never_changed() {
    let (mut s, id) = exchange("others-tasks");
    s.run("tasks.openShared", &json!({"email": "ana@contoso.example"})).unwrap();
    let list = shared_tasks_id("ana@contoso.example");
    let theirs = StoredTask {
        href: "task:AT1".into(),
        list: list.clone(),
        task: Task { uid: "task:AT1".into(), subject: "Ana's errand".into(), ..Default::default() },
        ..Default::default()
    };
    let sync = DavSync { checked: NOW, others_tasks: Some(vec![theirs]), ..Default::default() };
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(sync.clone()) });
    // Listed under the account, read-only, with their task.
    let pane = format!("{id}|{list}");
    let l = s.task_list(&pane).expect("listed in My Tasks");
    assert!(l.read_only && l.colleague.as_deref() == Some("ana@contoso.example"));
    let shown = s.todo_for(&pane, "", false);
    assert_eq!(shown.len(), 1);
    // No task command finds it, the list can't be renamed, and it isn't in the To-Do List.
    assert!(s.run("task.complete", &json!({"uid": "task:AT1"})).is_err());
    assert!(s.run("task.delete", &json!({"uid": "task:AT1"})).is_err());
    assert!(s.run("task.update", &json!({"uid": "task:AT1", "subject": "Mine now"})).is_err());
    assert_eq!(s.task_list_change(&pane).err(), Some(crate::TaskListRefusal::Colleague));
    assert!(!s.todo_for("todo", "", true).iter().any(|t| t.uid() == "task:AT1"));
    assert!(s.pim.get(&id).unwrap().tasks.is_empty(), "never among the account's own");
    // Closed: gone.
    s.run("tasks.closeShared", &json!({"email": "ana@contoso.example"})).unwrap();
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(sync) });
    assert!(s.pim.get(&id).unwrap().others_tasks.is_empty());
    assert!(s.task_list(&pane).is_none());
    done(s);
}

#[test]
fn only_an_exchange_account_opens_someone_elses() {
    let mut s = sample_session("others-imap");
    assert!(matches!(s.run("contacts.openShared", &json!({"email": "ana@contoso.example"})), Err(CmdError::Disabled(_))));
    assert!(matches!(s.run("tasks.openShared", &json!({"email": "ana@contoso.example"})), Err(CmdError::Disabled(_))));
    done(s);
}
