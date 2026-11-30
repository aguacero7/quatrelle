// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! How a text part's bytes are read: in the charset it names, as the reading pane, the list's
//! preview, a reply's quote and search all read them.

/// A message of one part of `content_type`, its body as it came.
fn message(content_type: &str, body: &[u8]) -> Vec<u8> {
    let mut raw = format!(
        "From: Studio <news@contoso.example>\r\nTo: riley@contoso.example\r\nSubject: Survey\r\nMessage-ID: <survey@contoso.example>\r\n\
         MIME-Version: 1.0\r\nContent-Type: {content_type}\r\nContent-Transfer-Encoding: 8bit\r\n\r\n"
    )
    .into_bytes();
    raw.extend_from_slice(body);
    raw
}

/// A part said to be ASCII (`us-ascii`, as a newsletter's HTML said) that writes « répondre »
/// in UTF-8, its hidden preview line too: read as UTF-8, in the message, in its list row's
/// preview and in what search finds, the text part's and the HTML part's alike. It read
/// « rÃ©pondre » (ASCII is read as Windows-1252).
#[test]
fn a_part_said_to_be_ascii_that_is_utf8_reads_as_utf8() {
    let words = "Une minute pour répondre à notre enquête";
    for (ct, body) in [
        ("text/html; charset=\"us-ascii\"", format!("<html><body><div style=\"display:none\">{words}</div><p>{words}</p></body></html>")),
        ("text/plain; charset=US-ASCII", format!("{words}\r\n")),
        ("text/plain; charset=ascii", format!("{words}\r\n")),
    ] {
        let raw = message(ct, body.as_bytes());
        let p = crate::parse(&raw).unwrap_or_else(|| panic!("{ct}: a message"));
        assert!(p.text.contains(words), "{ct}: the message's text: {}", p.text);
        let rich: String = p.rich.iter().flatten().map(|s| s.text.as_str()).collect();
        assert!(!rich.contains('Ã') && (rich.is_empty() || rich.contains(words)), "{ct}: the message as shown: {rich}");
        let preview = crate::preview_from_source(&raw);
        assert!(preview.contains("répondre") && !preview.contains('Ã'), "{ct}: the list's preview: {preview}");
        assert!(crate::search_text(&raw).contains("répondre"), "{ct}: what search finds");
    }
}

/// A part said to be ASCII that is: as before. One that isn't UTF-8 either (Latin-1 sent as
/// `us-ascii`): as before, read as Windows-1252. A part in another charset: in its own, even
/// when it's UTF-8 sent as Latin-1.
#[test]
fn other_parts_read_as_before() {
    let text = |ct: &str, body: &[u8]| crate::parse(&message(ct, body)).map(|p| p.text.trim().to_string()).unwrap_or_default();
    assert_eq!(text("text/plain; charset=us-ascii", b"Plain words, nothing else.\r\n"), "Plain words, nothing else.");
    assert_eq!(crate::preview_from_source(&message("text/plain; charset=us-ascii", b"Plain words, nothing else.\r\n")), "Plain words, nothing else.");
    assert_eq!(text("text/plain; charset=us-ascii", b"Caf\xe9 cr\xe8me\r\n"), "Café crème");
    assert_eq!(text("text/plain; charset=iso-8859-1", "répondre".as_bytes()), "rÃ©pondre");
    assert_eq!(text("text/plain", "répondre".as_bytes()), "répondre");
}

/// French words in a charset webmail sends them in: the bytes it sends, and the text they are.
struct Latin {
    charset: &'static str,
    bytes: &'static [u8],
    text: &'static str,
}

/// What every one of them has, then what only that one has (€ and œ are in ISO-8859-15 and
/// Windows-1252, at other places; ’ and — only in Windows-1252).
const LATIN: [Latin; 3] = [
    Latin {
        charset: "iso-8859-1",
        bytes: b"R\xe9union \xe0 l'\xe9cole : caf\xe9, cr\xe8me br\xfbl\xe9e, gar\xe7on, na\xefve, o\xf9 ? Prix : 12 \xa3, \xab oui \xbb.",
        text: "Réunion à l'école : café, crème brûlée, garçon, naïve, où ? Prix : 12 £, « oui ».",
    },
    Latin {
        charset: "iso-8859-15",
        bytes: b"R\xe9union \xe0 l'\xe9cole : caf\xe9, cr\xe8me br\xfbl\xe9e, gar\xe7on, na\xefve, o\xf9 ? Prix : 12 \xa4, une \xbduvre.",
        text: "Réunion à l'école : café, crème brûlée, garçon, naïve, où ? Prix : 12 €, une œuvre.",
    },
    Latin {
        charset: "windows-1252",
        bytes: b"R\xe9union \xe0 l'\xe9cole : caf\xe9, cr\xe8me br\xfbl\xe9e, gar\xe7on, na\xefve, o\xf9 ? Prix : 12 \x80, l\x92\x9cuvre \x97 fin.",
        text: "Réunion à l'école : café, crème brûlée, garçon, naïve, où ? Prix : 12 €, l’œuvre — fin.",
    },
];

/// `bytes` in quoted-printable (RFC 2045 §6.7), in lines of at most 76 characters.
fn quoted_printable(bytes: &[u8]) -> String {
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
    out
}

/// A text part: its `Content-Type`, and its bytes sent in `encoding` (`8bit`,
/// `quoted-printable` or `base64`).
fn part(content_type: &str, encoding: &str, bytes: &[u8]) -> Vec<u8> {
    let mut out = format!("Content-Type: {content_type}\r\nContent-Transfer-Encoding: {encoding}\r\n\r\n").into_bytes();
    match encoding {
        "quoted-printable" => out.extend_from_slice(quoted_printable(bytes).as_bytes()),
        "base64" => {
            let text = encodify::base64::STANDARD.encode(bytes);
            let lines: Vec<&[u8]> = text.as_bytes().chunks(76).collect();
            out.extend_from_slice(&lines.join(b"\r\n".as_slice()));
        }
        _ => out.extend_from_slice(bytes),
    }
    out.extend_from_slice(b"\r\n");
    out
}

/// A message whose text is `bytes`, its part said to be `content_type`, in `encoding`; with
/// `html`, `multipart/alternative` with that HTML part after it (as webmail sends).
pub(crate) fn sent(subject: &str, content_type: &str, encoding: &str, bytes: &[u8], html: Option<(&str, &[u8])>) -> Vec<u8> {
    let mut raw = format!(
        "From: Camille Martin <camille@contoso.example>\r\nTo: riley@contoso.example\r\nSubject: {subject}\r\n\
         Message-ID: <charset@contoso.example>\r\nDate: Mon, 30 Nov 2026 13:40:00 +0100\r\nMIME-Version: 1.0\r\n"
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

/// What the reading pane shows of a message: its formatted text when it has some (its HTML),
/// else its plain text.
fn shown(p: &crate::Parsed) -> String {
    let rich: String = p.rich.iter().map(|line| line.iter().map(|s| s.text.as_str()).collect::<String>()).collect::<Vec<_>>().join("\n");
    if rich.trim().is_empty() { p.text.clone() } else { rich }
}

/// Mail from webmail set to a French charset (ISO-8859-1, ISO-8859-15, Windows-1252), each in
/// 8-bit and in quoted-printable, as text alone and as text and HTML: the reading pane, the
/// list's preview, a reply's quote and search read its words, in the charset it names, the
/// transfer encoding undone; the preview is the start of the text the reading pane shows.
#[test]
fn mail_in_a_french_charset_reads_the_same_everywhere() {
    for l in &LATIN {
        let html: Vec<u8> = [b"<html><body><p>".as_slice(), l.bytes, b"</p></body></html>"].concat();
        for encoding in ["8bit", "quoted-printable"] {
            for with_html in [false, true] {
                let what = format!("{} {encoding} {}", l.charset, if with_html { "text and HTML" } else { "text" });
                let html_type = format!("text/html; charset={}", l.charset);
                let subject = format!("=?{}?Q?R=E9union_=E0_l'=E9cole?=", l.charset);
                let raw = sent(
                    &subject,
                    &format!("text/plain; charset=\"{}\"", l.charset),
                    encoding,
                    l.bytes,
                    with_html.then_some((html_type.as_str(), html.as_slice())),
                );
                let p = crate::parse(&raw).unwrap_or_else(|| panic!("{what}: a message"));
                assert_eq!(p.subject, "Réunion à l'école", "{what}: the subject");
                assert_eq!(p.text.trim(), l.text, "{what}: the text");
                assert_eq!(shown(&p).trim(), l.text, "{what}: the reading pane");
                let preview = crate::preview_from_source(&raw);
                assert_eq!(preview, l.text, "{what}: the list's preview");
                let row = crate::summary_from_full(&raw, Default::default(), Default::default(), 0, 0);
                assert_eq!((row.subject.as_str(), row.preview.as_str()), ("Réunion à l'école", l.text), "{what}: the list entry");
                assert!(crate::quoted_body(&p).0.contains(l.text), "{what}: a reply's quote");
                assert!(crate::search_text(&raw).contains(l.text), "{what}: what search finds");
            }
        }
    }
}

/// Text said to be UTF-8, or saying nothing, or naming a charset no one knows, whose bytes
/// aren't UTF-8 (Latin-1 or Windows-1252, as webmail sends it), whatever its transfer encoding
/// and with an HTML version or not: read as Windows-1252 in the reading pane, the preview and a
/// reply's quote, where every accented letter came out « � ».
#[test]
fn text_said_to_be_utf8_that_is_not_reads_as_windows_1252() {
    let l = &LATIN[2];
    for content_type in ["text/plain; charset=utf-8", "text/plain; charset=\"UTF-8\"", "text/plain", "text/plain; charset=x-unheard-of"] {
        for encoding in ["8bit", "quoted-printable", "base64"] {
            for with_html in [false, true] {
                let what = format!("{content_type} {encoding} {with_html}");
                // The HTML version says its letters by name, as webmail editors write them.
                let html = b"<html><body><p>R&eacute;union</p></body></html>".as_slice();
                let raw = sent("Meeting", content_type, encoding, l.bytes, with_html.then_some(("text/html; charset=utf-8", html)));
                let p = crate::parse(&raw).unwrap_or_else(|| panic!("{what}: a message"));
                assert_eq!(p.text.trim(), l.text, "{what}: the text");
                assert_eq!(crate::preview_from_source(&raw), l.text, "{what}: the list's preview");
                assert!(crate::quoted_body(&p).0.contains(if with_html { "Réunion" } else { l.text }), "{what}: a reply's quote");
                assert!(!crate::search_text(&raw).contains('\u{FFFD}'), "{what}: what search finds");
            }
        }
    }
}

/// As seen: webmail's message, subject « test éàç », text « éèàçê », came through a server
/// that wrote its text version from its HTML, the title (the subject) in UTF-8 and the letters
/// the HTML names (`&eacute;`) as Latin-1 bytes, the whole said to be UTF-8. The reading pane
/// showed the HTML right; the list's preview read « test éàç ����� ». What is UTF-8 stays so,
/// each other byte is read as Windows-1252.
#[test]
fn a_text_version_half_utf8_half_latin1_reads_whole() {
    let text = [b"test \xc3\xa9\xc3\xa0\xc3\xa7\r\n\r\n".as_slice(), b"\xe9\xe8\xe0\xe7\xea\r\n"].concat();
    let html = b"<html><head><title>test &eacute;&agrave;&ccedil;</title></head><body><p>&eacute;&egrave;&agrave;&ccedil;&ecirc;</p></body></html>";
    let raw = sent("test =?utf-8?Q?=C3=A9=C3=A0=C3=A7?=", "text/plain; charset=utf-8", "8bit", &text, Some(("text/html; charset=utf-8", html)));
    let p = crate::parse(&raw).unwrap_or_default();
    assert_eq!(p.subject, "test éàç");
    assert_eq!(shown(&p).trim(), "éèàçê", "the reading pane, as it was");
    assert_eq!(p.text.trim(), "test éàç\n\néèàçê");
    assert_eq!(crate::preview_from_source(&raw), "test éàç éèàçê");
}

/// Text that is UTF-8 is never read otherwise, whatever it says of itself: letters that look
/// like Latin-1 read as UTF-8 (« Ã© » stays « Ã© »), and a « � » the sender wrote stays.
#[test]
fn utf8_is_never_read_otherwise() {
    let words = "Ã© « déjà » \u{FFFD} 日本語 😀";
    for content_type in ["text/plain; charset=utf-8", "text/plain", "text/plain; charset=x-unheard-of"] {
        let raw = sent("UTF-8", content_type, "8bit", words.as_bytes(), None);
        assert_eq!(crate::parse(&raw).map(|p| p.text.trim().to_string()).unwrap_or_default(), words, "{content_type}");
        assert_eq!(crate::preview_from_source(&raw), words, "{content_type}");
    }
    assert_eq!(super::utf8_or_1252("a\u{e9}b".as_bytes()), std::borrow::Cow::Borrowed("a\u{e9}b"), "borrowed: nothing to read again");
    // A character cut short at the end is its bytes, as Windows-1252 reads them: Latin-1 that
    // ends in « é » (one byte) reads whole.
    assert_eq!(super::utf8_or_1252(b"caf\xe9"), "café");
    assert_eq!(super::utf8_or_1252(b"\xe9t\xe9 \xc3\xa9t\xc3\xa9"), "été été");
    assert_eq!(super::utf8_or_1252(b"\xf0\x9f\x98"), "ðŸ˜");
}

/// A text file attached, said to be UTF-8 but in Latin-1: shown as Windows-1252 reads it, and
/// saved as it came.
#[test]
fn a_text_file_said_to_be_utf8_that_is_not_shows_as_windows_1252() {
    let raw = b"From: camille@contoso.example\r\nSubject: Notes\r\nMIME-Version: 1.0\r\n\
        Content-Type: multipart/mixed; boundary=\"=-mix\"\r\n\r\n--=-mix\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nSee the notes.\r\n\
        --=-mix\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Disposition: attachment; filename=\"notes.txt\"\r\n\r\n\
        Caf\xe9 cr\xe8me\r\n--=-mix--\r\n";
    let index = crate::parse(raw).and_then(|p| p.attachments.first().map(|a| a.index)).unwrap_or(usize::MAX);
    assert_eq!(crate::attachment_text(raw, index).map(|t| t.trim().to_string()), Some("Café crème".to_string()));
    assert_eq!(crate::attachment_data(raw, index), Some(b"Caf\xe9 cr\xe8me".to_vec()), "saved as it came");
}

proptest::proptest! {
    /// Any text comes back as it is; any bytes come back as text without « � » but for one the
    /// bytes wrote in UTF-8, each byte that isn't UTF-8 one character.
    #[test]
    fn any_bytes_read_as_utf8_else_windows_1252(text in "\\PC{0,40}", bytes in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..200)) {
        proptest::prop_assert_eq!(super::utf8_or_1252(text.as_bytes()), std::borrow::Cow::Borrowed(text.as_str()));
        let read = super::utf8_or_1252(&bytes);
        let wrote_one = bytes.windows(3).any(|w| w == "\u{FFFD}".as_bytes());
        proptest::prop_assert!(wrote_one || !read.contains('\u{FFFD}'), "{:?} read {:?}", bytes, read);
        proptest::prop_assert!(read.chars().count() <= bytes.len());
    }
}
