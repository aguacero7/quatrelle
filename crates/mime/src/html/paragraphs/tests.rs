// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Paragraphs spaced as a browser spaces them, on messages made up here: Word's, a browser's own,
//! left open, hostile.

use super::*;

/// The lines a message's HTML reads as (its style sheet written on its elements first, as a
/// message is read), `""` for an empty one.
fn lines(html: &str) -> Vec<String> {
    html_to_rich(&crate::layout::inline_css(html)).iter().map(|l| l.iter().map(|s| s.text.as_str()).collect()).collect()
}

/// A message as Word and Outlook write one: their style sheet, then `body`.
fn word(body: &str) -> String {
    format!(
        "<html><head><style><!-- p.MsoNormal, li.MsoNormal, div.MsoNormal {{margin:0cm; font-size:12.0pt; font-family:\"Aptos\",sans-serif}} --></style></head>\
         <body><div class=\"WordSection1\">{body}</div></body></html>"
    )
}

/// Word's paragraphs (its style sheet sets them no margin) are lines one under the other, as
/// Outlook and browsers show them: an empty line parted every two. An empty paragraph is the
/// empty line it is, two are two; a line break inside one stays a line.
#[test]
fn word_paragraphs_are_lines_one_under_the_other() {
    let body = "<p class=\"MsoNormal\">Bonjour,<o:p></o:p></p>\
                <p class=\"MsoNormal\"><o:p>&nbsp;</o:p></p>\
                <p class=\"MsoNormal\">Voici le point de la semaine.<o:p></o:p></p>\
                <p class=\"MsoNormal\">Les chiffres suivent demain.<o:p></o:p></p>\
                <p class=\"MsoNormal\"><o:p>&nbsp;</o:p></p>\
                <p class=\"MsoNormal\"><o:p>&nbsp;</o:p></p>\
                <p class=\"MsoNormal\">Bonne journée,<br>Camille<o:p></o:p></p>";
    assert_eq!(
        lines(&word(body)),
        ["Bonjour,", "", "Voici le point de la semaine.", "Les chiffres suivent demain.", "", "", "Bonne journée,", "Camille"]
    );
}

/// The margins as a browser reads them: a paragraph keeps its empty line unless both its margins,
/// above and below, are none, by the last declaration of each (an `!important` one over the
/// others). One that sets no margin keeps a browser's.
#[test]
fn a_paragraph_keeps_its_room_unless_its_margins_are_none() {
    let pair = |style: &str| format!("<p style=\"{style}\">Un</p><p style=\"{style}\">Deux</p>");
    assert_eq!(lines("<p>Un</p><p>Deux</p>"), ["Un", "", "Deux"]);
    for (style, tight) in [
        ("", false),
        ("color:#333333", false),
        ("margin:0", true),
        ("MARGIN:0CM", true),
        ("margin:0px 0 0 0", true),
        ("margin:0 5px", true),
        ("margin-top:0cm;margin-bottom:.0001pt", true),
        ("margin:0 0 12px", false),
        ("margin:0;margin-bottom:10px", false),
        ("margin-bottom:0", false),
        ("margin:10px;margin-top:0;margin-bottom:0", true),
        ("margin:0 !important;margin:1em", true),
        ("margin:0;margin:1em !important", false),
        ("margin:auto", true),
        ("margin:calc(0px + 0px)", false),
        ("mso-margin-top-alt:auto;mso-margin-bottom-alt:auto", false),
    ] {
        let expected: &[&str] = if tight { &["Un", "Deux"] } else { &["Un", "", "Deux"] };
        assert_eq!(lines(&pair(style)), expected, "{style:?}");
    }
}

/// A paragraph made a block ends where a browser ends it: at the end of the box around it (what
/// follows isn't put in that box, here red), at another paragraph left open, at a box that starts.
#[test]
fn a_paragraph_left_open_ends_where_a_browser_ends_it() {
    let rich = html_to_rich("<div style=\"color:#c00000\"><p style=\"margin:0\">Rouge</div><p style=\"margin:0\">Noir</p>");
    let colours: Vec<(String, Option<[u8; 3]>)> = rich.iter().flatten().map(|s| (s.text.clone(), s.color)).collect();
    assert_eq!(colours, [("Rouge".to_string(), Some([0xc0, 0, 0])), ("Noir".to_string(), None)]);
    assert_eq!(lines("<p style=\"margin:0\">Un<p style=\"margin:0\">Deux<p style=\"margin:0\">Trois"), ["Un", "Deux", "Trois"]);
    assert_eq!(lines("<p style=\"margin:0\"><b>Un</b><ul><li>Deux</li></ul>"), ["Un", "• Deux"]);
}

/// Only a paragraph's tag as a browser reads it is changed: not one written in a comment, a style
/// sheet or a script, nor a word that begins like one. Upper case is a paragraph too.
#[test]
fn only_paragraphs_a_browser_reads_are_changed() {
    let left = "<!--<p style=\"margin:0\">--><style>p {margin:0}</style><script>x='<p style=\"margin:0\">'</script><pre style=\"margin:0\">x</pre>";
    assert!(matches!(tight_paragraphs(left), Cow::Borrowed(_)));
    assert_eq!(
        tight_paragraphs("<P STYLE=\"MARGIN:0\">Un</P><param style=\"margin:0\">"),
        "<div STYLE=\"MARGIN:0\">Un</div><param style=\"margin:0\">"
    );
}

/// Hostile paragraphs: never closed by the thousand, nested past the elements kept track of, ends
/// of boxes never opened, a tag left open at the end. Read without a panic, in one pass.
#[test]
fn hostile_paragraphs_are_survived() {
    let open = "<p style=\"margin:0\">x".repeat(20_000);
    let deep = format!("<p style=\"margin:0\">{}x{}</p>after", "<span>".repeat(5_000), "</span>".repeat(5_000));
    let ends = format!("<p style=\"margin:0\">x{}<p>y</p>", "</div>".repeat(5_000));
    let left = "<p style=\"margin:0\">x</p><p style=\"margin:0".to_string();
    for html in [open, deep, ends, left] {
        let tight = tight_paragraphs(&html);
        assert!(tight.len() <= html.len() * 3, "bounded");
        assert!(!html_to_rich(&html).is_empty(), "the words are read");
    }
}
