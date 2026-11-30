// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Mail in a French charset as webmail sends it, for the tests of each way a list row gets its
//! preview (with the folder's sync, opened, downloaded ahead): the messages, and what their rows'
//! previews must read, the start of the text the reading pane shows.

use quatrelle_mime as mime;

/// One message: what it is, its source (its Message-ID `<french-N@contoso.example>`, N its place
/// in [`all`]) and the words its row's preview must read.
pub(crate) struct French {
    pub what: String,
    pub raw: Vec<u8>,
    pub words: &'static str,
}

/// The charsets webmail set to French sends in: the bytes it sends, and the text they are.
const LATIN: [(&str, &[u8], &str); 3] = [
    (
        "iso-8859-1",
        b"R\xe9union \xe0 l'\xe9cole : caf\xe9, cr\xe8me br\xfbl\xe9e, gar\xe7on, o\xf9 ? Prix : 12 \xa3, \xab oui \xbb.",
        "Réunion à l'école : café, crème brûlée, garçon, où ? Prix : 12 £, « oui ».",
    ),
    (
        "iso-8859-15",
        b"R\xe9union \xe0 l'\xe9cole : caf\xe9, cr\xe8me br\xfbl\xe9e, gar\xe7on, o\xf9 ? Prix : 12 \xa4, une \xbduvre.",
        "Réunion à l'école : café, crème brûlée, garçon, où ? Prix : 12 €, une œuvre.",
    ),
    (
        "windows-1252",
        b"R\xe9union \xe0 l'\xe9cole : caf\xe9, cr\xe8me br\xfbl\xe9e, gar\xe7on, o\xf9 ? Prix : 12 \x80, l\x92\x9cuvre \x97 fin.",
        "Réunion à l'école : café, crème brûlée, garçon, où ? Prix : 12 €, l’œuvre — fin.",
    ),
];

/// `bytes` in quoted-printable (RFC 2045 §6.7), in lines of at most 76 characters.
fn quoted_printable(bytes: &[u8]) -> Vec<u8> {
    let (mut out, mut line) = (String::new(), 0usize);
    for b in bytes {
        let piece = if *b >= 0x80 || *b == b'=' { format!("={b:02X}") } else { char::from(*b).to_string() };
        if line + piece.len() > 75 {
            out.push_str("=\r\n");
            line = 0;
        }
        line += piece.len();
        out.push_str(&piece);
    }
    out.into_bytes()
}

/// A text part of `content_type`, its bytes in `encoding` (`8bit` or `quoted-printable`).
fn part(content_type: &str, encoding: &str, bytes: &[u8]) -> Vec<u8> {
    let mut out = format!("Content-Type: {content_type}\r\nContent-Transfer-Encoding: {encoding}\r\n\r\n").into_bytes();
    out.extend(if encoding == "quoted-printable" { quoted_printable(bytes) } else { bytes.to_vec() });
    out.extend_from_slice(b"\r\n");
    out
}

/// Message `n`: its text `bytes` said to be `content_type`; with `html`, `multipart/alternative`
/// with that HTML part (its type, its bytes) after it.
fn message(n: usize, subject: &str, content_type: &str, encoding: &str, bytes: &[u8], html: Option<(&str, &[u8])>) -> Vec<u8> {
    let mut raw = format!(
        "From: Camille Martin <camille@contoso.example>\r\nTo: riley@contoso.example\r\nSubject: {subject}\r\n\
         Message-ID: <french-{n}@contoso.example>\r\nDate: Mon, 30 Nov 2026 13:{:02}:00 +0100\r\nMIME-Version: 1.0\r\n",
        n % 60
    )
    .into_bytes();
    match html {
        None => raw.extend(part(content_type, encoding, bytes)),
        Some((html_type, html)) => {
            raw.extend_from_slice(b"Content-Type: multipart/alternative; boundary=\"=-alt\"\r\n\r\n--=-alt\r\n");
            raw.extend(part(content_type, encoding, bytes));
            raw.extend_from_slice(b"--=-alt\r\n");
            raw.extend(part(html_type, encoding, html));
            raw.extend_from_slice(b"--=-alt--\r\n");
        }
    }
    raw
}

/// Every message: in each charset, 8-bit and quoted-printable, text alone and with HTML; in
/// Windows-1252 said to be UTF-8 or saying nothing; and as seen, a server's text version half
/// UTF-8 (the subject, as the HTML's title) and half Latin-1, said to be UTF-8.
pub(crate) fn all() -> Vec<French> {
    let mut out = Vec::new();
    for (charset, bytes, words) in LATIN {
        let html = [b"<html><body><p>".as_slice(), bytes, b"</p></body></html>"].concat();
        for encoding in ["8bit", "quoted-printable"] {
            for with_html in [false, true] {
                let html_type = format!("text/html; charset={charset}");
                let raw = message(
                    out.len(),
                    &format!("=?{charset}?Q?R=E9union?="),
                    &format!("text/plain; charset=\"{charset}\""),
                    encoding,
                    bytes,
                    with_html.then_some((html_type.as_str(), html.as_slice())),
                );
                out.push(French { what: format!("{charset}, {encoding}, html {with_html}"), raw, words });
            }
        }
    }
    let (_, bytes, words) = LATIN[2];
    let named = b"<html><body><p>R&eacute;union</p></body></html>".as_slice();
    for content_type in ["text/plain; charset=utf-8", "text/plain"] {
        for encoding in ["8bit", "quoted-printable"] {
            for with_html in [false, true] {
                let raw = message(out.len(), "Meeting", content_type, encoding, bytes, with_html.then_some(("text/html; charset=utf-8", named)));
                out.push(French { what: format!("Windows-1252 as « {content_type} », {encoding}, html {with_html}"), raw, words });
            }
        }
    }
    let text = [b"test \xc3\xa9\xc3\xa0\xc3\xa7\r\n\r\n".as_slice(), b"\xe9\xe8\xe0\xe7\xea\r\n"].concat();
    let html = b"<html><head><title>test &eacute;&agrave;&ccedil;</title></head><body><p>&eacute;&egrave;&agrave;&ccedil;&ecirc;</p></body></html>";
    let raw = message(
        out.len(),
        "test =?utf-8?Q?=C3=A9=C3=A0=C3=A7?=",
        "text/plain; charset=utf-8",
        "8bit",
        &text,
        Some(("text/html; charset=utf-8", html)),
    );
    out.push(French { what: "as seen: half UTF-8, half Latin-1".into(), raw, words: "test éàç éèàçê" });
    out
}

/// Message `n`'s row in a folder's list.
pub(crate) fn row(fs: &quatrelle_store::FolderState, n: usize) -> &quatrelle_model::Summary {
    let id = format!("french-{n}@contoso.example");
    fs.messages.iter().find(|m| m.message_id == id).unwrap_or_else(|| panic!("message {n} isn't listed"))
}

/// A row's preview, got `how`, is the start of the text the reading pane shows of its message
/// (its plain text), the words it was written with, and no « � ».
pub(crate) fn check(f: &French, preview: &str, how: &str) {
    let shown = mime::parse(&f.raw).map(|p| p.text).unwrap_or_default();
    assert_eq!(preview, mime::preview(&shown), "{how}, {}: the start of the reading pane's text", f.what);
    assert_eq!(preview, f.words, "{how}, {}", f.what);
}
