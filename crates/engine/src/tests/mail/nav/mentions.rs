// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Engine tests: a received message that mentions the account's own address (`@…` as a
//! mailto link in its HTML) is marked once its source came, the mark is kept with the folder on
//! disk, and the Mentioned filter keeps exactly those messages.

use super::*;
use crate::mime;

/// Mentions the account (riley@studio.example), as a mention is written.
const MENTION: &str = "From: Zoe Park <zoe@studio.example>\r\nTo: Riley Moreno <riley@studio.example>\r\nSubject: Rentrée\r\n\
Date: Fri, 16 Oct 2026 09:00:00 +0000\r\nMessage-ID: <mention1@x>\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
<p>Salut <a href=\"mailto:riley@studio.example\">@Riley</a>, à jeudi !</p>\r\n";
/// Plain HTML, no mention.
const PLAIN: &str = "From: Zoe Park <zoe@studio.example>\r\nTo: Riley Moreno <riley@studio.example>\r\nSubject: Ordinaire\r\n\
Date: Fri, 16 Oct 2026 09:10:00 +0000\r\nMessage-ID: <plain1@x>\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
<p>Salut Riley, à jeudi !</p>\r\n";
/// Mentions someone else.
const OTHER: &str = "From: Zoe Park <zoe@studio.example>\r\nTo: Riley Moreno <riley@studio.example>\r\nSubject: Pour Zoe\r\n\
Date: Fri, 16 Oct 2026 09:20:00 +0000\r\nMessage-ID: <other1@x>\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
<p><a href=\"mailto:zoe@studio.example\">@Zoe</a> will be there.</p>\r\n";

/// A message put in the sample Inbox, its source on disk; its key.
fn deliver(store: &Store, uid: u32, raw: &[u8]) -> MessageKey {
    let mut fs = store.load_folder("sample", "INBOX").unwrap();
    let key = MessageKey { account: "sample".into(), folder: "INBOX".into(), validity: fs.validity, uid };
    store.write_body(&key, raw).unwrap();
    fs.messages.insert(0, mime::summary_from_full(raw, key.clone(), Default::default(), raw.len() as u32, NOW));
    store.save_folder("sample", "INBOX", &fs).unwrap();
    key
}

#[test]
fn a_received_mention_is_marked_once_and_kept_by_the_filter() {
    let store = Store::memory();
    sample::seed_if_empty(&store, NOW).unwrap();
    let mentioned = deliver(&store, 9001, MENTION.as_bytes());
    let plain = deliver(&store, 9002, PLAIN.as_bytes());
    let other = deliver(&store, 9003, OTHER.as_bytes());
    let mut s = Session::open(Some(store.clone()), quatrelle_model::dates::Clock::new(NOW, 0));
    s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
    assert!(s.list.iter().all(|m| !m.mentioned), "nothing marked before the source came");
    for key in [&mentioned, &plain, &other] {
        let raw = store.read_body(key).unwrap();
        s.apply(Event::Body { key: key.clone(), raw });
    }
    let marked = |s: &Session, key: &MessageKey| s.summary(key).is_some_and(|m| m.mentioned);
    assert!(marked(&s, &mentioned), "the mention of me is marked");
    assert!(!marked(&s, &plain));
    assert!(!marked(&s, &other), "a mention of someone else isn't mine");
    // The list's entry has it too.
    assert!(s.list.iter().find(|m| m.key.uid == 9001).is_some_and(|m| m.mentioned));
    // The mark is kept with the folder on disk: a session opened again reads it, and the
    // source coming again doesn't change anything.
    let raw = store.read_body(&mentioned).unwrap();
    s.apply(Event::Body { key: mentioned.clone(), raw });
    assert!(marked(&s, &mentioned));
    drop(s);
    let st = store.load_folder("sample", "INBOX").unwrap();
    assert!(st.messages.iter().find(|m| m.key.uid == 9001).is_some_and(|m| m.mentioned));
    assert!(st.messages.iter().find(|m| m.key.uid == 9002).is_some_and(|m| !m.mentioned));
    let mut s = Session::open(Some(store), quatrelle_model::dates::Clock::new(NOW, 0));
    s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
    assert!(s.list.iter().find(|m| m.key.uid == 9001).is_some_and(|m| m.mentioned), "read back from disk");
    // The Mentioned filter keeps exactly it.
    s.run("list.filter", &json!({"value": "mentioned"})).unwrap();
    let subjects: Vec<&str> = s.list.iter().map(|m| m.subject.as_str()).collect();
    assert_eq!(subjects, ["Rentrée"], "{subjects:?}");
    // All again: everything is listed, the mark still on the mention.
    s.run("list.filter", &json!({"value": "all"})).unwrap();
    assert_eq!(s.list.iter().filter(|m| m.mentioned).count(), 1);
    done(s);
}
