// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! A list row's preview over IMAP, whichever way its message's source came: with the folder's
//! sync, opened, or downloaded ahead later: the start of the text the reading pane shows, read in
//! the charset the message names.

use super::*;
use crate::fakes::french_mail;

/// Mail from webmail set to a French charset (ISO-8859-1, ISO-8859-15, Windows-1252, 8-bit and
/// quoted-printable, text alone and with HTML), and Windows-1252 said to be UTF-8: its row's
/// preview reads as the reading pane does, downloaded with the list, opened, or downloaded ahead.
#[test]
fn imap_previews_read_mail_in_a_french_charset_as_the_reading_pane_does() {
    let mail = french_mail::all();
    let st = State::new();
    for f in &mail {
        st.lock().unwrap().add_raw("INBOX", f.raw.clone());
    }
    // Downloaded with the folder's list (its newest messages).
    let store = store("french-with-the-list");
    let mut c = login(&st);
    sync_folder(&mut c, &store, "a1", "INBOX", &SyncOptions::default()).unwrap();
    let fs = store.load_folder("a1", "INBOX").unwrap();
    for (n, f) in mail.iter().enumerate() {
        let m = french_mail::row(&fs, n);
        assert!(store.has_body(&m.key), "{}: downloaded", f.what);
        french_mail::check(f, &m.preview, "downloaded with the list");
    }
    let _ = std::fs::remove_dir_all(store.root());

    // Listed without sources, then opened: the row as the window takes it, and as kept.
    let store = self::store("french-opened");
    let opts = SyncOptions { prefetch: 0, ..Default::default() };
    sync_folder(&mut c, &store, "a1", "INBOX", &opts).unwrap();
    let listed = store.load_folder("a1", "INBOX").unwrap();
    for (n, f) in mail.iter().enumerate() {
        let key = french_mail::row(&listed, n).key.clone();
        let (_, filled) = crate::sync::fetch_body(&mut c, &store, &key).unwrap();
        french_mail::check(f, &filled.map(|m| m.preview).unwrap_or_default(), "opened");
        french_mail::check(f, &french_mail::row(&store.load_folder("a1", "INBOX").unwrap(), n).preview, "opened, as kept");
    }
    let _ = std::fs::remove_dir_all(store.root());

    // Listed without sources, then downloaded ahead.
    let store = self::store("french-ahead");
    sync_folder(&mut c, &store, "a1", "INBOX", &opts).unwrap();
    assert_eq!(crate::sync::download_ahead(&mut c, &store, "a1", "INBOX", &opts, 100).unwrap(), 0);
    let fs = store.load_folder("a1", "INBOX").unwrap();
    for (n, f) in mail.iter().enumerate() {
        french_mail::check(f, &french_mail::row(&fs, n).preview, "downloaded ahead");
    }
    let _ = std::fs::remove_dir_all(store.root());
}
