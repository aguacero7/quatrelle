// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Someone else's Contacts and Tasks opened here by their address: read from their mailbox,
//! read-only, the tasks kept apart; one that can't be read says why and keeps what was read.

use quatrelle_model::pim::{Pim, shared_book_id, shared_tasks_id};

use super::*;

#[test]
fn someone_elses_contacts_and_tasks_are_read_read_only() {
    let mut d = Data::default();
    d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    d.folder("Calendar", None, Some("calendar"), "IPF.Appointment");
    d.folder("Contacts", None, Some("contacts"), "IPF.Contact");
    d.folder("Tasks", None, Some("tasks"), "IPF.Task");
    let card = parse("<t:Contact><t:DisplayName>Ana's client</t:DisplayName></t:Contact>");
    d.pim.push(("AC1".into(), "mailbox:ana@contoso.example:contacts".into(), card.kids[0].clone()));
    let task = parse("<t:Task><t:ItemClass>IPM.Task</t:ItemClass><t:Subject>Ana's errand</t:Subject><t:Status>NotStarted</t:Status></t:Task>");
    d.pim.push(("AT1".into(), "mailbox:ana@contoso.example:tasks".into(), task.kids[0].clone()));
    let server = serve(d);
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "zoe@contoso.example").unwrap();

    let pim = Pim {
        shared_books: vec!["ana@contoso.example".into(), "gone@contoso.example".into()],
        shared_tasks: vec!["ana@contoso.example".into()],
        ..Default::default()
    };
    let read = crate::ews_pim::sync(&c, &pim, 1_792_000_000).unwrap();
    let books = read.books.clone().unwrap();
    let ana = books.iter().find(|b| b.id == shared_book_id("ana@contoso.example")).expect("Ana's contacts listed");
    assert!(ana.read_only && ana.name == "ana@contoso.example");
    assert!(read.cards.iter().any(|k| k.book == ana.id && k.card.name == "Ana's client"));
    // One that can't be read: listed still, read-only, and said.
    let gone = books.iter().find(|b| b.id == shared_book_id("gone@contoso.example")).expect("listed");
    assert!(gone.read_only);
    assert!(read.errors.iter().any(|e| e.starts_with("gone@contoso.example's contacts")), "{:?}", read.errors);
    // Ana's tasks apart from the account's own, in their list, never to be sent.
    let others = read.others_tasks.clone().unwrap();
    assert_eq!(others.len(), 1);
    assert!(others[0].task.subject == "Ana's errand" && others[0].list == shared_tasks_id("ana@contoso.example") && !others[0].dirty);
    assert!(!read.tasks.clone().unwrap_or_default().iter().any(|t| t.task.subject == "Ana's errand"));
}
