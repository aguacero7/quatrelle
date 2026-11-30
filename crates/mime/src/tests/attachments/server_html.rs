// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! A message kept in plain text that comes back from its server with an HTML part made of its
//! text (a `<pre>` holding it) is read as the text it is; an HTML with anything more stays HTML.

/// A message of a text part and an HTML part, side by side (`multipart/alternative`).
fn both(text: &str, text_type: &str, html: &str) -> Vec<u8> {
    format!(
        "From: Riley <riley@studio.example>\r\nTo: ana@contoso.example\r\nSubject: Draft\r\nMessage-ID: <draft@studio.example>\r\n\
         MIME-Version: 1.0\r\nContent-Type: multipart/alternative; boundary=\"b\"\r\n\r\n\
         --b\r\nContent-Type: {text_type}\r\nContent-Transfer-Encoding: 8bit\r\n\r\n{text}\r\n\
         --b\r\nContent-Type: text/html; charset=utf-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n{html}\r\n--b--\r\n"
    )
    .into_bytes()
}

/// Whether the message is read as HTML: formatted, and its HTML kept to take it up again.
fn read_as_html(raw: &[u8]) -> bool {
    let p = crate::parse(raw).expect("a message");
    let html = crate::html_body(raw).is_some();
    assert_eq!(p.had_html, html, "the reading and the draft's HTML agree");
    assert_eq!(!p.rich.is_empty(), html, "formatted only when it's HTML");
    html
}

/// The server's `<pre>` of the text: gromox's, Exchange's (a style sheet, a `<div>` around it,
/// references for `&` and `<`), and one beside a flowed text part (its lines joined): the text.
#[test]
fn a_pre_of_the_text_part_is_the_text_part() {
    let text = "Texte du brouillon, repris ensuite.";
    let gromox = "<html><head><meta name=\"Generator\" content=\"gromox-texttohtml\">\
                  <meta http-equiv=\"Content-Type\" content=\"text/html; charset=utf-8\"></head>\r\n\
                  <body><pre>Texte du brouillon, repris ensuite.</pre></body></html>";
    let raw = both(text, "text/plain; charset=utf-8", gromox);
    assert!(!read_as_html(&raw), "gromox's");
    assert_eq!(crate::parse(&raw).map(|p| p.text.trim().to_string()).as_deref(), Some(text));
    let signs = "Tom & Ana <team>\r\nsecond line";
    let exchange = "<html><head><style><!-- p {margin:0} --></style></head><body>\
                    <div style=\"font-family:Calibri\"><PRE style=\"white-space:pre-wrap\">Tom &amp; Ana &lt;team&gt;\r\nsecond line</PRE></div>\
                    </body></html>";
    assert!(!read_as_html(&both(signs, "text/plain; charset=utf-8", exchange)), "Exchange's");
    let flowed = "A line written long enough that \r\nit was flowed onto two.";
    let joined = "<pre>A line written long enough that it was flowed onto two.</pre>";
    assert!(!read_as_html(&both(flowed, "text/plain; charset=utf-8; format=flowed", joined)), "flowed");
}

/// An HTML with more than the text stays HTML: other words, words outside the `<pre>`, a
/// picture, a table, two `<pre>`s, no `<pre>` at all.
#[test]
fn an_html_with_more_than_its_text_stays_html() {
    let text = "Hello Ana";
    for html in [
        "<pre>Hello Ana, and welcome</pre>",
        "<p>Before</p><pre>Hello Ana</pre>",
        "<pre>Hello Ana</pre><div>-- <br>Riley</div>",
        "<pre>Hello Ana</pre><img src=\"cid:logo\">",
        "<pre>Hello <img src=\"cid:logo\"> Ana</pre>",
        "<table><tr><td><pre>Hello Ana</pre></td></tr></table>",
        "<pre>Hello</pre><pre>Ana</pre>",
        "<p>Hello <b>Ana</b></p>",
        "<prefix>Hello Ana</prefix>",
    ] {
        assert!(read_as_html(&both(text, "text/plain; charset=utf-8", html)), "{html}");
    }
}
