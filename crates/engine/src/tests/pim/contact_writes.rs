// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Engine tests: a contact changed or moved where its server keeps it. How the server had it is
//! kept until it's sent (Exchange is sent only what changed); a move between the account's own
//! books keeps its item, and a sync answering late never takes the move back; an Exchange contact
//! never leaves for somewhere it would be made again; a contact group on Exchange isn't changed
//! here; on CardDAV the old copy of a moved card goes only once the new one is made.

use quatrelle_model::pim::{BookInfo, DavSync, StoredCard};
use quatrelle_model::vcard::Card;

use super::*;

/// An on-premises Exchange account with its Contacts and another book, each holding a contact
/// kept on the server, and a contact group.
fn exchange(name: &str) -> (Session, String) {
    let mut s = Session::open(Some(temp(name)), quatrelle_model::dates::Clock::new(NOW, 0));
    let id = s
        .run("account.add", &json!({"email": "zoe@contoso.example", "password": "pw", "ews": "https://mail.contoso.example/EWS/Exchange.asmx"}))
        .unwrap()["account"]
        .as_str()
        .unwrap()
        .to_string();
    s.take_jobs();
    let p = s.pim_mut(&id);
    p.books = vec![
        BookInfo { id: "ews:contacts".into(), name: "Contacts".into(), ..Default::default() },
        BookInfo { id: "ews:book:F1".into(), name: "Clients".into(), ..Default::default() },
    ];
    for (book, uid, name) in [("ews:contacts", "C1", "Zoe Park"), ("ews:book:F1", "C2", "Ana Lima")] {
        let card = Card { uid: uid.into(), name: name.into(), ..Default::default() };
        p.cards.push(StoredCard { book: book.into(), href: format!("contact:{uid}"), etag: "k".into(), card, dirty: false });
    }
    let team = Card { uid: "G1".into(), name: "Team".into(), extra: vec!["KIND:group".into()], ..Default::default() };
    p.cards.push(StoredCard { book: "ews:contacts".into(), href: "contact:G1".into(), etag: "k".into(), card: team, dirty: false });
    (s, id)
}

fn card<'a>(s: &'a Session, id: &str, uid: &str) -> &'a StoredCard {
    s.pim[id].cards.iter().find(|c| c.card.uid == uid).unwrap()
}

/// What the server had is kept from the first change, not the next; once the sync has sent it,
/// it goes.
#[test]
fn a_contact_changed_keeps_how_its_server_had_it_until_sent() {
    let (mut s, id) = exchange("contact-base");
    let before = card(&s, &id, "C1").card.clone();
    s.run("contact.categorize", &json!({"uid": "C1", "category": "Golf"})).unwrap();
    s.run("contact.private", &json!({"uid": "C1"})).unwrap();
    let base = s.pim[&id].card_bases.get("contact:C1").expect("kept").clone();
    assert_eq!((base.book.as_str(), &base.card), ("ews:contacts", &before), "as the server had it, before either change");
    let sent = card(&s, &id, "C1").clone();
    s.apply_dav(&id, &DavSync { carddav_home: Some("ews".into()), pushed_cards: vec![StoredCard { dirty: false, ..sent }], ..Default::default() });
    assert!(!card(&s, &id, "C1").dirty && s.pim[&id].card_bases.is_empty(), "sent: nothing more kept");
    // Deleted: what's kept of it goes too.
    s.run("contact.private", &json!({"uid": "C2"})).unwrap();
    s.run("contact.delete", &json!({"uid": "C2"})).unwrap();
    assert!(s.pim[&id].card_bases.is_empty());
    done(s);
}

/// Moved between the account's books: the same contact with its item, to move at the next sync;
/// a sync that was on its way with an earlier change doesn't take it back.
#[test]
fn a_contact_moved_on_exchange_keeps_its_item() {
    let (mut s, id) = exchange("contact-move-in-place");
    s.run("contact.categorize", &json!({"uid": "C1", "category": "Golf"})).unwrap();
    // The sync sending that change starts; the contact is moved meanwhile.
    let on_its_way = card(&s, &id, "C1").clone();
    s.run("contact.move", &json!({"uid": "C1", "book": "ews:book:F1"})).unwrap();
    let moved = card(&s, &id, "C1");
    assert_eq!((moved.href.as_str(), moved.book.as_str(), moved.dirty), ("contact:C1", "ews:book:F1", true));
    assert!(s.pim[&id].deleted.is_empty(), "nothing deleted: the item moves");
    assert_eq!(s.pim[&id].card_bases["contact:C1"].book, "ews:contacts", "where the server has it");
    // That sync answers: the change made, in the Contacts still.
    s.apply_dav(
        &id,
        &DavSync { carddav_home: Some("ews".into()), pushed_cards: vec![StoredCard { dirty: false, ..on_its_way }], ..Default::default() },
    );
    let after = card(&s, &id, "C1");
    assert_eq!((after.book.as_str(), after.dirty), ("ews:book:F1", true), "the move still to make");
    assert_eq!(s.pim[&id].card_bases["contact:C1"].book, "ews:contacts");
    // The next one moved it: under the item Exchange gave it there.
    let moved = StoredCard { href: "contact:C9".into(), dirty: false, ..card(&s, &id, "C1").clone() };
    s.apply_dav(&id, &DavSync { carddav_home: Some("ews".into()), pushed_cards: vec![moved], ..Default::default() });
    let done_move = card(&s, &id, "C1");
    assert_eq!((done_move.href.as_str(), done_move.book.as_str(), done_move.dirty), ("contact:C9", "ews:book:F1", false));
    assert!(s.pim[&id].card_bases.is_empty() && s.pim[&id].deleted.is_empty());
    done(s);
}

/// An Exchange contact isn't made again elsewhere (another account, a book kept here); a contact
/// group is moved but not changed.
#[test]
fn an_exchange_contact_never_leaves_to_be_made_again() {
    let (mut s, id) = exchange("contact-stays");
    s.pim_mut(&id).books.push(BookInfo { id: "local:L1".into(), name: "Here".into(), ..Default::default() });
    let other = s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    s.take_jobs();
    s.pim_mut(&other).books.push(BookInfo { id: quatrelle_model::pim::LOCAL.into(), name: "Contacts".into(), ..Default::default() });
    for (account, book) in [(id.as_str(), "local:L1"), (other.as_str(), quatrelle_model::pim::LOCAL)] {
        let e = s.run("contact.move", &json!({"uid": "C1", "account": account, "book": book})).unwrap_err();
        assert!(e.to_string().contains("would be lost"), "{book}: {e}");
    }
    assert_eq!((card(&s, &id, "C1").book.as_str(), s.pim[&id].deleted.len()), ("ews:contacts", 0));
    for (cmd, params) in [
        ("contact.private", json!({"uid": "G1"})),
        ("contact.categorize", json!({"uid": "G1", "category": "Golf"})),
        ("contact.flag", json!({"uid": "G1", "due": "today"})),
        ("contact.update", json!({"uid": "G1", "name": "Team 2"})),
    ] {
        let e = s.run(cmd, &params).unwrap_err();
        assert!(e.to_string().contains("contact group"), "{cmd}: {e}");
    }
    assert!(!card(&s, &id, "G1").dirty && s.card_change_refused("G1").is_some());
    s.run("contact.move", &json!({"uid": "G1", "book": "ews:book:F1"})).unwrap();
    assert_eq!(card(&s, &id, "G1").book, "ews:book:F1", "moved as it is");
    done(s);
}

/// CardDAV: a card moved is made in its new book first; the copy in the old one is deleted only
/// once the server has the new one (it has no Deleted Items to take it back from).
#[test]
fn a_card_moved_on_carddav_is_deleted_where_it_was_only_once_made() {
    let mut s = Session::open(Some(temp("card-move-dav")), quatrelle_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "zoe@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    s.take_jobs();
    let (a, b) = ("https://dav.studio.example/card/zoe/a/", "https://dav.studio.example/card/zoe/b/");
    let p = s.pim_mut(&id);
    p.carddav_home = Some("https://dav.studio.example/card/zoe/".into());
    p.books =
        vec![BookInfo { id: a.into(), name: "A".into(), ..Default::default() }, BookInfo { id: b.into(), name: "B".into(), ..Default::default() }];
    let ana = Card { uid: "ana".into(), name: "Ana".into(), ..Default::default() };
    p.cards.push(StoredCard { book: a.into(), href: format!("{a}ana.vcf"), etag: "e1".into(), card: ana, dirty: false });
    s.run("contact.move", &json!({"uid": "ana", "book": b})).unwrap();
    assert!(s.pim[&id].deleted.is_empty(), "not deleted before it's made");
    // A sync where the card couldn't be made: still nothing deleted.
    s.apply_dav(
        &id,
        &DavSync { carddav_home: Some("https://dav.studio.example/card/zoe/".into()), errors: vec!["b: 507".into()], ..Default::default() },
    );
    assert!(s.pim[&id].deleted.is_empty() && card(&s, &id, "ana").dirty);
    // Made in B: the copy in A goes at the next sync.
    let made = StoredCard { href: format!("{b}ana.vcf"), etag: "e2".into(), dirty: false, ..card(&s, &id, "ana").clone() };
    s.apply_dav(&id, &DavSync { carddav_home: Some("https://dav.studio.example/card/zoe/".into()), pushed_cards: vec![made], ..Default::default() });
    let p = &s.pim[&id];
    assert_eq!(p.deleted.iter().map(|t| (t.href.as_str(), t.etag.as_str())).collect::<Vec<_>>(), [(format!("{a}ana.vcf").as_str(), "e1")]);
    assert_eq!(card(&s, &id, "ana").href, format!("{b}ana.vcf"));
    done(s);
}

/// A CardDAV book deleted here: off the books at once, but what only this computer has of it
/// (a contact changed here, one never sent, a flag kept here) is kept until the server has
/// deleted it; refused, all of it comes back; done, nothing more is kept.
#[test]
fn a_book_deleted_here_comes_back_whole_when_its_server_refuses() {
    use quatrelle_model::pim::BookChange;
    let mut s = Session::open(Some(temp("book-delete-refused")), quatrelle_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "zoe@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    s.take_jobs();
    let (home, main, a) =
        ("https://dav.studio.example/card/zoe/", "https://dav.studio.example/card/zoe/main/", "https://dav.studio.example/card/zoe/a/");
    let p = s.pim_mut(&id);
    p.carddav_home = Some(home.into());
    p.books = vec![
        BookInfo { id: main.into(), name: "Main".into(), ..Default::default() },
        BookInfo { id: a.into(), name: "A".into(), ctag: "c1".into(), ..Default::default() },
    ];
    let card = |uid: &str, href: &str, dirty: bool| StoredCard {
        book: a.into(),
        href: href.into(),
        etag: "e".into(),
        card: Card { uid: uid.into(), name: uid.to_uppercase(), ..Default::default() },
        dirty,
    };
    p.cards = vec![card("kept", &format!("{a}kept.vcf"), false), card("changed", &format!("{a}changed.vcf"), true), card("new", "", true)];
    s.run("contact.flag", &json!({"uid": "kept", "due": "2026-12-04"})).unwrap();
    s.run("book.delete", &json!({"account": id, "book": a})).unwrap();
    assert!(s.find_person("kept").is_none() && s.find_person("new").is_none() && s.contact_flag("kept").is_none(), "gone from here");
    let waiting = &s.pim[&id].books_deleting;
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].unsent.iter().map(|c| c.card.uid.as_str()).collect::<Vec<_>>(), ["changed", "new"]);
    assert!(waiting[0].flags.contains_key("kept"));
    // The server refuses: the book comes back, as it has it, and what only this computer had.
    let server_copy = StoredCard {
        dirty: false,
        card: Card { uid: "changed".into(), name: "Old".into(), ..Default::default() },
        ..card("changed", &format!("{a}changed.vcf"), false)
    };
    let refused = DavSync {
        carddav_home: Some(home.into()),
        books: Some(vec![
            BookInfo { id: main.into(), name: "Main".into(), ..Default::default() },
            BookInfo { id: a.into(), name: "A".into(), ctag: "c2".into(), ..Default::default() },
        ]),
        cards: vec![card("kept", &format!("{a}kept.vcf"), false), server_copy],
        synced_books: vec![a.into()],
        book_changes_refused: vec![BookChange::Delete { book: a.into() }],
        errors: vec!["address books: the server refused the change (HTTP 403)".into()],
        ..Default::default()
    };
    s.apply_dav(&id, &refused);
    let p = &s.pim[&id];
    assert!(p.books.iter().any(|b| b.id == a) && p.book_changes.is_empty() && p.books_deleting.is_empty());
    assert!(s.find_person("kept").is_some() && s.find_person("new").is_some_and(|x| x.book == a));
    let changed = p.cards.iter().filter(|c| c.card.uid == "changed").collect::<Vec<_>>();
    assert!(changed.len() == 1 && changed[0].dirty && changed[0].card.name == "CHANGED", "the change made here, still to send");
    assert_eq!(s.contact_flag("kept").map(|f| f.due), Some("2026-12-04".into()), "its flag back");
    // Deleted again, and done this time: nothing more kept.
    s.run("book.delete", &json!({"account": id, "book": a})).unwrap();
    let done_sync = DavSync {
        carddav_home: Some(home.into()),
        books: Some(vec![BookInfo { id: main.into(), name: "Main".into(), ..Default::default() }]),
        book_changes_done: vec![BookChange::Delete { book: a.into() }],
        ..Default::default()
    };
    s.apply_dav(&id, &done_sync);
    assert!(s.pim[&id].books_deleting.is_empty() && s.contact_flag("kept").is_none() && s.find_person("new").is_none());
    done(s);
}

/// A contact deleted takes the flag kept here for it along; at the limit, those of contacts gone
/// make room. A contact made here in a book the server no longer lists goes to its main book.
#[test]
fn flags_go_with_their_contacts_and_a_new_contact_finds_a_book() {
    use quatrelle_model::vcard::ContactFlag;
    let mut s = sample_session("flags-go");
    let uid = s.pim["sample"].cards[0].card.uid.clone();
    s.run("contact.flag", &json!({"uid": uid, "due": "2026-12-04"})).unwrap();
    s.run("contact.delete", &json!({"uid": uid})).unwrap();
    assert!(s.prefs.contact_flags.is_empty(), "gone with it");
    for i in 0..crate::session::pim::MAX_CONTACT_FLAGS {
        s.prefs.contact_flags.insert(format!("sample\u{1f}gone{i}"), ContactFlag::default());
    }
    let other = s.pim["sample"].cards[0].card.uid.clone();
    s.run("contact.flag", &json!({"uid": other, "due": "today"})).unwrap();
    assert_eq!(s.prefs.contact_flags.len(), 1, "room made");
    done(s);
    let mut s = Session::open(Some(temp("unsent-refiled")), quatrelle_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "zoe@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    s.take_jobs();
    let (home, main, gone) =
        ("https://dav.studio.example/card/zoe/", "https://dav.studio.example/card/zoe/main/", "https://dav.studio.example/card/zoe/old/");
    let p = s.pim_mut(&id);
    p.carddav_home = Some(home.into());
    p.books = vec![
        BookInfo { id: main.into(), name: "Main".into(), ..Default::default() },
        BookInfo { id: gone.into(), name: "Old".into(), ..Default::default() },
    ];
    let card = Card { uid: "new".into(), name: "New".into(), ..Default::default() };
    p.cards.push(StoredCard { book: gone.into(), card, dirty: true, ..Default::default() });
    let listed = vec![BookInfo { id: main.into(), name: "Main".into(), ..Default::default() }];
    s.apply_dav(&id, &DavSync { carddav_home: Some(home.into()), books: Some(listed), ..Default::default() });
    let p = &s.pim[&id];
    assert_eq!(p.cards.iter().find(|c| c.card.uid == "new").map(|c| (c.book.as_str(), c.dirty)), Some((main, true)));
    done(s);
}
