// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! Tests of the EWS transport: the server searched (`QueryString`, every folder's answer).

use super::super::sync::aqs_of;
use super::*;

#[test]
fn a_query_is_put_in_the_servers_own_words() {
    // The words, and the fields Exchange knows; what only the local index can answer for is
    // left out rather than sent as nonsense.
    assert_eq!(aqs_of("deepseek"), "deepseek");
    assert_eq!(aqs_of("deepseek report"), "deepseek report");
    assert_eq!(aqs_of("from:ada subject:\"shot list\""), "from:ada subject:\"shot list\"");
    assert_eq!(aqs_of("\"shot list\""), "\"shot list\"");
    assert_eq!(aqs_of("is:unread deepseek"), "deepseek");
    assert_eq!(aqs_of("is:unread"), "");
    assert_eq!(aqs_of("-pizza lunch"), "lunch", "a negation stays with the index");
}

#[test]
fn a_search_finds_a_message_whose_text_is_only_on_the_server() {
    let mut d = crate::fakes::fake_ews::Data::default();
    d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    let archive = d.folder("Archive", None, None, "IPF.Note");
    let inbox = d.by_name("Inbox").map(|f| f.id.clone()).unwrap_or_default();
    // An old one: this computer has neither its headers nor its body.
    d.deliver(
        &archive,
        b"From: Ada <ada@example.org>\r\nTo: riley@contoso.example\r\nSubject: Old notes\r\nDate: Tue, 01 Feb 2005 09:00:00 +0000\r\n\r\nwe tried deepseek in the lab\r\n",
        true,
        "2005-02-01T09:00:00Z",
    );
    d.deliver(
        &inbox,
        b"From: Bob <bob@example.org>\r\nTo: riley@contoso.example\r\nSubject: Lunch\r\nDate: Wed, 21 Oct 2026 09:00:00 +0000\r\n\r\npizza?\r\n",
        false,
        "2026-10-21T09:00:00Z",
    );
    let server = crate::fakes::fake_ews::serve(d);
    let user = format!("{}\\{}", crate::fakes::fake_ews::DOMAIN, crate::fakes::fake_ews::USER);
    let c = Client::connect(&server.url, &user, crate::fakes::fake_ews::PASSWORD, "riley@contoso.example").unwrap();
    let mut st = State::default();
    let folders: Vec<String> = list_folders(&c, &mut st, "a1").unwrap().folders.into_iter().map(|f| f.path).collect();
    assert!(folders.len() >= 2, "{folders:?}");
    // The word is in a body that was never downloaded: the server answers anyway, with the
    // headers the list shows.
    let found = search(&c, &mut st, "a1", &folders, "deepseek", 50).unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].subject, "Old notes");
    assert_eq!(found[0].from.email, "ada@example.org");
    assert_eq!(found[0].key.folder, "Archive", "the folder it came from");
    assert_eq!(found[0].date, 1_107_248_400);
    assert_eq!(found[0].key.account, "a1");
    // Nothing in the inbox has the word.
    assert!(search(&c, &mut st, "a1", &folders, "pizza", 50).unwrap().iter().all(|m| m.subject != "Old notes"));
    assert_eq!(search(&c, &mut st, "a1", &folders, "lunch", 50).unwrap().len(), 1);
    // Two searches, one numbering: the same message keeps its key.
    let again = search(&c, &mut st, "a1", &folders, "deepseek", 50).unwrap();
    assert_eq!(again[0].key, found[0].key);
}

#[test]
fn a_message_the_search_found_can_be_read() {
    // Three recent ones and an old one outside the window this computer keeps: the search is
    // the only way to it, and it has to be readable from what the search answered.
    let mut d = crate::fakes::fake_ews::Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    for n in 1..=3 {
        let raw = format!(
            "From: Bob <bob@example.org>\r\nTo: riley@contoso.example\r\nSubject: Note {n}\r\nDate: Tue, 20 Oct 2026 09:0{n}:00 +0000\r\n\r\nhello {n}\r\n"
        );
        d.deliver(&inbox, raw.as_bytes(), false, &format!("2026-10-20T09:0{n}:00Z"));
    }
    let old = d.deliver(
        &inbox,
        b"From: Ada <ada@example.org>\r\nTo: riley@contoso.example\r\nSubject: Old notes\r\nDate: Tue, 01 Feb 2005 09:00:00 +0000\r\n\r\nwe tried deepseek in the lab\r\n",
        true,
        "2005-02-01T09:00:00Z",
    );
    let _ = old;
    let server = crate::fakes::fake_ews::serve(d);
    let dir = std::env::temp_dir().join(format!("quatrelle-ews-search-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = Store::open(&dir).unwrap();
    let user = format!("{}\\{}", crate::fakes::fake_ews::DOMAIN, crate::fakes::fake_ews::USER);
    let c = Client::connect(&server.url, &user, crate::fakes::fake_ews::PASSWORD, "riley@contoso.example").unwrap();
    let mut st = State::default();
    list_folders(&c, &mut st, "a1").unwrap();
    let opts = SyncOptions { window: 3, prefetch: 0, ..Default::default() };
    sync_folder(&c, &mut st, &store, "a1", "INBOX", &opts).unwrap();
    assert_eq!(store.load_folder("a1", "INBOX").unwrap().messages.len(), 3, "the old one is out of the window");
    let hits = search(&c, &mut st, "a1", &["INBOX".to_string()], "deepseek", 50).unwrap();
    assert_eq!(hits.len(), 1);
    let (raw, _) = fetch_body(&c, &mut st, &store, &hits[0].key).unwrap();
    assert!(String::from_utf8_lossy(&raw).contains("deepseek"), "read from the id the search numbered");
    assert!(store.read_body(&hits[0].key).is_some(), "kept like any other message");
    let _ = std::fs::remove_dir_all(&dir);
}
