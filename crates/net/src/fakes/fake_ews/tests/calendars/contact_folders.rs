// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! The account's other address books on Exchange: its plain contacts folders read as books, a
//! contact made in one going there with its categories, private mark and flag, and books made,
//! renamed and deleted here done on the server first; someone else's Contacts and Tasks opened
//! here ([`others`]).

use quatrelle_model::pim::{BookChange, Pim, StoredCard};
use quatrelle_model::vcard::{Card, ContactFlag};

use super::*;

mod others;

#[test]
fn other_address_books_are_read_written_made_renamed_and_deleted() {
    let mut d = Data::default();
    d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    d.folder("Deleted Items", None, Some("deleteditems"), "IPF.Note");
    d.folder("Calendar", None, Some("calendar"), "IPF.Appointment");
    let contacts = d.folder("Contacts", None, Some("contacts"), "IPF.Contact");
    let clients = d.folder("Clients", Some(&contacts), None, "IPF.Contact");
    let cache = d.folder("Recipient Cache", Some(&contacts), None, "IPF.Contact.RecipientCache");
    let ana = parse(
        "<t:Contact><t:Sensitivity>Private</t:Sensitivity><t:Categories><t:String>Golf</t:String><t:String> </t:String></t:Categories>\
         <t:ExtendedProperty><t:ExtendedFieldURI PropertyTag=\"0x1090\" PropertyType=\"Integer\"/><t:Value>2</t:Value></t:ExtendedProperty>\
         <t:DisplayName>Ana Lima</t:DisplayName></t:Contact>",
    );
    d.pim.push(("C1".into(), clients.clone(), ana.kids[0].clone()));
    let cached = parse("<t:Contact><t:DisplayName>Someone Cached</t:DisplayName></t:Contact>");
    d.pim.push(("C2".into(), cache, cached.kids[0].clone()));
    let server = serve(d);
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "zoe@contoso.example").unwrap();

    // Read: the Contacts first, then the plain folder under it; Exchange's own kind left out.
    let mut pim = Pim::default();
    let first = crate::ews_pim::sync(&c, &pim, 1_792_000_000).unwrap();
    assert!(first.errors.is_empty(), "{:?}", first.errors);
    let books = first.books.clone().unwrap();
    let ids: Vec<&str> = books.iter().map(|b| b.id.as_str()).collect();
    let clients_book = format!("{}{clients}", crate::ews_pim::BOOK);
    assert_eq!(ids.first().copied(), Some(crate::ews_pim::CONTACTS), "new contacts still go to the Contacts");
    assert!(ids.contains(&clients_book.as_str()) && books.len() == 2, "{ids:?}");
    let read = first.cards.iter().find(|k| k.card.name == "Ana Lima").expect("read");
    assert_eq!(read.book, clients_book);
    assert_eq!((read.card.categories.clone(), read.card.private), (vec!["Golf".to_string()], true));
    assert_eq!(read.card.flag, Some(ContactFlag { due: String::new(), done: false }));
    assert!(!first.cards.iter().any(|k| k.card.name == "Someone Cached"));

    // A contact made in that book goes there, with its marks.
    pim.books = books;
    pim.cards = first.cards.clone();
    let card = Card {
        uid: "new".into(),
        name: "Bruno Costa".into(),
        categories: vec!["Clients".into(), "Golf".into()],
        private: true,
        flag: Some(ContactFlag { due: "2026-12-04".into(), done: false }),
        ..Default::default()
    };
    pim.cards.push(StoredCard { book: clients_book.clone(), card, dirty: true, ..Default::default() });
    let second = crate::ews_pim::sync(&c, &pim, 1_792_000_100).unwrap();
    assert!(second.errors.is_empty(), "{:?}", second.errors);
    let pushed = second.pushed_cards.iter().find(|k| k.card.name == "Bruno Costa").expect("pushed");
    assert_eq!(pushed.book, clients_book);
    {
        let data = server.data.lock().unwrap();
        let (_, folder, el) = data.pim.iter().find(|(_, _, el)| el.text_of("DisplayName") == Some("Bruno Costa")).expect("made");
        assert_eq!(*folder, clients, "in its own book's folder");
        assert_eq!(el.text_of("Sensitivity"), Some("Private"));
        let cats: Vec<&str> = el.child("Categories").map(|c| c.children("String").map(|s| s.text.as_str()).collect()).unwrap_or_default();
        assert_eq!(cats, ["Clients", "Golf"]);
        let props: Vec<String> = el.children("ExtendedProperty").map(|p| p.text_of("Value").unwrap_or_default().to_string()).collect();
        assert!(props.contains(&"2".to_string()) && props.contains(&"2026-12-04T00:00:00Z".to_string()), "{props:?}");
    }
    let back = second.cards.iter().find(|k| k.card.name == "Bruno Costa").expect("read back");
    assert_eq!(back.card.flag, Some(ContactFlag { due: "2026-12-04".into(), done: false }), "its flag and day read back");

    // Books made, renamed and deleted here: done first, then listed as the server has them.
    pim.books = second.books.clone().unwrap();
    pim.cards.clear();
    pim.book_changes = vec![
        BookChange::Create { name: "Suppliers".into() },
        BookChange::Rename { book: clients_book.clone(), name: "Customers".into() },
        BookChange::Rename { book: crate::ews_pim::CONTACTS.into(), name: "Mine".into() },
        BookChange::Delete { book: crate::ews_pim::CONTACTS.into() },
    ];
    let third = crate::ews_pim::sync(&c, &pim, 1_792_000_200).unwrap();
    assert_eq!(third.book_changes_done, pim.book_changes[..2], "done");
    assert_eq!(third.book_changes_refused, pim.book_changes[2..], "given up");
    assert_eq!(third.errors.len(), 2, "the Contacts is never changed from here: {:?}", third.errors);
    let names: Vec<String> = third.books.clone().unwrap().iter().map(|b| b.name.clone()).collect();
    assert!(names.contains(&"Suppliers".to_string()) && names.contains(&"Customers".to_string()), "{names:?}");
    let suppliers = third.books.clone().unwrap().into_iter().find(|b| b.name == "Suppliers").unwrap();
    pim.books = third.books.clone().unwrap();
    pim.book_changes = vec![BookChange::Delete { book: suppliers.id.clone() }];
    let fourth = crate::ews_pim::sync(&c, &pim, 1_792_000_300).unwrap();
    assert!(fourth.errors.is_empty(), "{:?}", fourth.errors);
    assert!(fourth.books.unwrap().iter().all(|b| b.id != suppliers.id), "into Deleted Items, out of the list");
    let data = server.data.lock().unwrap();
    let bin = data.folders.iter().find(|f| f.known.as_deref() == Some("deleteditems")).map(|f| f.id.clone());
    assert_eq!(data.folders.iter().find(|f| format!("{}{}", crate::ews_pim::BOOK, f.id) == suppliers.id).map(|f| Some(f.parent.clone())), Some(bin));
}

/// A book or a task list holding another (Outlook nests folders): deleting it would take the one
/// inside without its having been named, so it's refused, with the name of what's inside, and
/// the folders stay; one holding none goes. One made again (a sync that made it didn't get to say
/// so) is as good as made.
#[test]
fn a_folder_holding_another_is_not_deleted() {
    let mut d = Data::default();
    d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    let bin = d.folder("Deleted Items", None, Some("deleteditems"), "IPF.Note");
    d.folder("Calendar", None, Some("calendar"), "IPF.Appointment");
    let contacts = d.folder("Contacts", None, Some("contacts"), "IPF.Contact");
    let clients = d.folder("Clients", Some(&contacts), None, "IPF.Contact");
    let france = d.folder("France", Some(&clients), None, "IPF.Contact");
    let tasks = d.folder("Tasks", None, Some("tasks"), "IPF.Task");
    let errands = d.folder("Errands", Some(&tasks), None, "IPF.Task");
    d.folder("Shops", Some(&errands), None, "IPF.Task");
    let server = serve(d);
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "zoe@contoso.example").unwrap();
    let book = |id: &str| format!("{}{id}", crate::ews_pim::BOOK);
    let list = |id: &str| format!("{}{id}", crate::ews_pim::TASK_LIST);
    let pim = Pim {
        book_changes: vec![BookChange::Delete { book: book(&clients) }, BookChange::Create { name: "Clients".into() }],
        task_list_changes: vec![quatrelle_model::pim::TaskListChange::Delete { list: list(&errands) }],
        ..Default::default()
    };
    let sync = crate::ews_pim::sync(&c, &pim, 1_792_000_000).unwrap();
    assert_eq!(sync.book_changes_refused, pim.book_changes[..1], "refused: {:?}", sync.errors);
    assert_eq!(sync.book_changes_done, pim.book_changes[1..], "a name there already is as good as made");
    assert!(sync.errors.iter().any(|e| e.contains("France")), "what's inside named: {:?}", sync.errors);
    assert!(sync.errors.iter().any(|e| e.contains("Shops")), "{:?}", sync.errors);
    assert_eq!(sync.task_list_changes_done, pim.task_list_changes, "given up, said");
    {
        let data = server.data.lock().unwrap();
        let parent = |id: &str| data.folders.iter().find(|f| f.id == id).map(|f| f.parent.clone());
        assert_eq!((parent(&clients), parent(&errands)), (Some(contacts.clone()), Some(tasks.clone())), "both still there");
    }
    let books = sync.books.clone().unwrap();
    assert!(books.iter().any(|b| b.id == book(&clients)) && books.iter().any(|b| b.id == book(&france)), "listed as they are");
    // The one inside holds none: it goes.
    let pim = Pim { book_changes: vec![BookChange::Delete { book: book(&france) }], ..Default::default() };
    let again = crate::ews_pim::sync(&c, &pim, 1_792_000_100).unwrap();
    assert_eq!((again.book_changes_done.clone(), again.errors.len()), (pim.book_changes.clone(), 0), "{:?}", again.errors);
    let data = server.data.lock().unwrap();
    assert_eq!(data.folders.iter().find(|f| f.id == france).map(|f| f.parent.clone()), Some(bin));
}
