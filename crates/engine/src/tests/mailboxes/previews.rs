// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Engine tests: a list row's preview kept with « � » (read before text said to be UTF-8 that
//! isn't was read as Windows-1252) is worked out again from its source when the row is shown.

use super::*;

/// The message seen: its text version half UTF-8 (its subject, the HTML's title) and half
/// Latin-1, said to be UTF-8, its HTML right.
const SEEN: &[u8] = b"From: camille@contoso.example\r\nSubject: test =?utf-8?Q?=C3=A9=C3=A0=C3=A7?=\r\nMIME-Version: 1.0\r\n\
    Content-Type: multipart/alternative; boundary=\"=-alt\"\r\n\r\n--=-alt\r\nContent-Type: text/plain; charset=utf-8\r\n\
    Content-Transfer-Encoding: 8bit\r\n\r\ntest \xc3\xa9\xc3\xa0\xc3\xa7\r\n\r\n\xe9\xe8\xe0\xe7\xea\r\n--=-alt\r\n\
    Content-Type: text/html; charset=utf-8\r\n\r\n<html><head><title>test &eacute;&agrave;&ccedil;</title></head>\
    <body><p>&eacute;&egrave;&agrave;&ccedil;&ecirc;</p></body></html>\r\n--=-alt--\r\n";

/// Rows kept with a preview of « � »: worked out again from the source when it's here (once),
/// shown as kept while it isn't, and again once it comes; a row's good preview stays as kept,
/// and so does one its source writes « � » in itself.
#[test]
fn a_preview_kept_with_replaced_letters_is_read_again_from_its_source() {
    let store = temp("previews-garbled");
    store.save_accounts(&[quatrelle_model::AccountConfig { id: "a1".into(), email: "riley@contoso.example".into(), ..Default::default() }]).unwrap();
    let inbox =
        quatrelle_model::Folder { account: "a1".into(), path: "INBOX".into(), role: FolderRole::Inbox, selectable: true, ..Default::default() };
    store.save_folders("a1", &[inbox]).unwrap();
    let key = |uid| MessageKey { account: "a1".into(), folder: "INBOX".into(), validity: 1, uid };
    let kept = [(1, "test éàç \u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}"), (2, "R\u{FFFD}union"), (3, "As listed"), (4, "Garbled \u{FFFD}")];
    let mut st = quatrelle_store::FolderState { validity: 1, uid_next: 5, ..Default::default() };
    for (uid, preview) in kept {
        st.messages.push(Summary {
            key: key(uid),
            subject: format!("Mail {uid}"),
            date: NOW - i64::from(uid),
            preview: preview.into(),
            ..Default::default()
        });
    }
    store.write_body(&key(1), SEEN).unwrap();
    store.write_body(&key(3), b"From: a@contoso.example\r\nSubject: Mail 3\r\n\r\nOther words.\r\n").unwrap();
    store.write_body(&key(4), "From: a@contoso.example\r\nSubject: Mail 4\r\n\r\nGarbled \u{FFFD} as sent.\r\n".as_bytes()).unwrap();
    store.save_folder("a1", "INBOX", &st).unwrap();
    let mut s = Session::open(Some(store.clone()), quatrelle_model::dates::Clock::new(NOW, 0));
    s.run("folder.open", &json!({"account": "a1", "folder": "INBOX"})).unwrap();
    let wanted = |s: &Session| {
        let mut v: Vec<u32> = s.list.iter().filter(|m| s.preview_wanted(m)).map(|m| m.key.uid).collect();
        v.sort_unstable();
        v
    };
    let preview = |s: &Session, uid| s.list.iter().find(|m| m.key == key(uid)).map(|m| s.preview_of(m).to_string()).unwrap_or_default();
    assert_eq!(wanted(&s), [1, 2, 4], "a good preview isn't read again");
    let rows: Vec<MessageKey> = [1, 2, 4].into_iter().map(key).collect();
    assert!(!s.fill_previews(&rows));
    assert_eq!(preview(&s, 1), "test éàç éèàçê", "read again from its source");
    assert_eq!(preview(&s, 2), "R\u{FFFD}union", "as kept while its source isn't here");
    assert_eq!(preview(&s, 3), "As listed");
    assert_eq!(preview(&s, 4), "Garbled \u{FFFD} as sent.", "read again, once");
    assert!(wanted(&s).is_empty());
    // Its source downloaded meanwhile: a minute later the row is read again.
    store.write_body(&key(2), b"From: a@contoso.example\r\nSubject: Mail 2\r\nContent-Type: text/plain\r\n\r\nR\xe9union\r\n").unwrap();
    s.set_clock(NOW + 61, 0);
    assert_eq!(wanted(&s), [2]);
    s.fill_previews(&[key(2)]);
    assert_eq!(preview(&s, 2), "Réunion");
    done(s);
}
