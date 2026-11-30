// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! The blocks of a layout, on messages made up here: Word's paragraphs in a table's cell and
//! around it.

use super::*;

/// Each cell's lines, `""` for an empty one, row by row.
fn cells(html: &str) -> Vec<Vec<Vec<String>>> {
    let blocks = html_layout(&inline_css(html));
    let Some(Block::Table(t)) = blocks.iter().find(|b| matches!(b, Block::Table(_))) else { panic!("a table: {blocks:?}") };
    t.rows
        .iter()
        .map(|row| {
            row.iter()
                .map(|c| {
                    c.blocks
                        .iter()
                        .flat_map(|b| match b {
                            Block::Text(lines) => lines.iter().map(|l| l.iter().map(|s| s.text.as_str()).collect::<String>()).collect(),
                            Block::Table(_) => vec!["<table>".to_string()],
                        })
                        .collect()
                })
                .collect()
        })
        .collect()
}

/// A table of two bordered cells, `first` in the first, a word in the second, after the
/// paragraphs `before` outside it, with Word's style sheet.
fn word_table(before: &str, first: &str) -> String {
    format!(
        "<html><head><style><!-- p.MsoNormal, li.MsoNormal, div.MsoNormal {{margin:0cm; font-size:12.0pt}} --></style></head>\
         <body><div class=\"WordSection1\">{before}<table border=\"1\" cellspacing=\"0\" cellpadding=\"0\" style=\"border-collapse:collapse\"><tr>\
         <td width=\"365\" valign=\"top\" style=\"border:solid #A3A3A3 1.0pt;padding:4.0pt\">{first}</td>\
         <td width=\"120\" valign=\"top\" style=\"border:solid #A3A3A3 1.0pt;padding:4.0pt\"><p class=\"MsoNormal\">Fin<o:p></o:p></p></td>\
         </tr></table></div></body></html>"
    )
}

/// Two of Word's paragraphs in a cell (its style sheet sets them no margin) are two lines, one
/// under the other, as Outlook and browsers show them: an empty line parted them. An empty
/// paragraph between two is the empty line it is; a line break inside one stays a line.
#[test]
fn word_paragraphs_in_a_cell_follow_one_another() {
    let two = "<p class=\"MsoNormal\">Premier paragraphe de la cellule.<o:p></o:p></p>\
               <p class=\"MsoNormal\">Second paragraphe, juste dessous.<o:p></o:p></p>";
    assert_eq!(cells(&word_table("", two))[0][0], ["Premier paragraphe de la cellule.", "Second paragraphe, juste dessous."]);
    let apart =
        "<p class=\"MsoNormal\">Haut<o:p></o:p></p><p class=\"MsoNormal\"><o:p>&nbsp;</o:p></p><p class=\"MsoNormal\">Bas<br>et suite<o:p></o:p></p>";
    assert_eq!(cells(&word_table("", apart))[0][0], ["Haut", "", "Bas", "et suite"]);
}

/// The margins as a browser reads them: a paragraph keeps its empty line unless both its
/// margins, above and below, are none, by the last declaration of each (an `!important` one
/// over the others).
#[test]
fn a_paragraph_keeps_its_room_unless_its_margins_are_none() {
    let pair = |style: &str| format!("<p style=\"{style}\">Un</p><p style=\"{style}\">Deux</p>");
    for (style, tight) in [
        ("", false),
        ("margin:0", true),
        ("margin:0px 0 0 0", true),
        ("margin-top:0cm;margin-bottom:.0001pt", true),
        ("margin:0 0 12px", false),
        ("margin:0;margin-bottom:10px", false),
        ("margin-bottom:0", false),
        ("margin:10px;margin-top:0;margin-bottom:0", true),
        ("margin:0 !important;margin:1em", true),
        ("margin:0;margin:1em !important", false),
        ("margin:auto", true),
        ("mso-margin-top-alt:auto;mso-margin-bottom-alt:auto", false),
    ] {
        let lines = &cells(&word_table("", &pair(style)))[0][0];
        let expected: &[&str] = if tight { &["Un", "Deux"] } else { &["Un", "", "Deux"] };
        assert_eq!(lines, expected, "{style:?}");
    }
}

/// Outside a table, Word's paragraphs follow one another too, as in a browser (and as a message
/// without a table reads them): they stood a line apart there.
#[test]
fn word_paragraphs_outside_a_table_follow_one_another() {
    let before = "<p class=\"MsoNormal\">Bonjour,<o:p></o:p></p><p class=\"MsoNormal\">Voici le relevé.<o:p></o:p></p>";
    let blocks = html_layout(&inline_css(&word_table(before, "<p class=\"MsoNormal\">Cellule<o:p></o:p></p>")));
    let Some(Block::Text(lines)) = blocks.first() else { panic!("text first: {blocks:?}") };
    let texts: Vec<String> = lines.iter().map(|l| l.iter().map(|s| s.text.as_str()).collect()).collect();
    assert_eq!(texts, ["Bonjour,", "Voici le relevé."]);
}

/// Paragraphs nested past the depth the layout reads, a thousand of them: copied as they are,
/// without a panic.
#[test]
fn deep_paragraphs_are_survived() {
    let deep = format!("{}<p style=\"margin:0\">x</p>{}", "<span>".repeat(300), "</span>".repeat(300));
    let many = "<p style=\"margin:0\">x</p>".repeat(1000);
    for first in [deep, many] {
        let rows = cells(&word_table("", &first));
        assert!(rows.first().and_then(|r| r.first()).is_some_and(|c| !c.is_empty()), "the cell's text");
    }
}

/// A message as Word writes one: its style sheet, then `body`.
fn word_doc(body: &str) -> String {
    format!(
        "<html><head><style><!-- p.MsoNormal, li.MsoNormal, div.MsoNormal {{margin:0cm; font-size:12.0pt}} --></style></head>\
         <body><div class=\"WordSection1\">{body}</div></body></html>"
    )
}

/// A report's table of one row: `cell` in its first bordered cell, a word in the second.
fn report(cell: &str) -> String {
    format!(
        "<table border=\"1\" cellspacing=\"0\" cellpadding=\"0\" style=\"border-collapse:collapse\"><tr>\
         <td width=\"365\" valign=\"top\" style=\"border:solid #A3A3A3 1.0pt;padding:4.0pt\">{cell}</td>\
         <td width=\"120\" valign=\"top\" style=\"border:solid #A3A3A3 1.0pt;padding:4.0pt\"><p class=\"MsoNormal\">Fin<o:p></o:p></p></td>\
         </tr></table>"
    )
}

/// The message's blocks as laid out: a text as its lines (`""` for an empty one), a table as
/// `<table>`.
fn laid(html: &str) -> Vec<String> {
    html_layout(&inline_css(html))
        .iter()
        .flat_map(|b| match b {
            Block::Text(lines) => lines.iter().map(|l| l.iter().map(|s| s.text.as_str()).collect::<String>()).collect(),
            Block::Table(_) => vec!["<table>".to_string()],
        })
        .collect()
}

/// Word's empty paragraph between a table and the text after it is the empty line a browser
/// shows there, and so is one before a table, or one alone between two: they were lost (the
/// converter takes off a text's empty lines at its start and its end). The last words of the
/// message are followed by nothing.
#[test]
fn an_empty_paragraph_beside_a_table_keeps_its_line() {
    let empty = "<p class=\"MsoNormal\"><o:p>&nbsp;</o:p></p>";
    let cell = "<p class=\"MsoNormal\">Client A<o:p></o:p></p>";
    let html = word_doc(&format!(
        "<p class=\"MsoNormal\">Voici le relevé.<o:p></o:p></p>{empty}{}{empty}<p class=\"MsoNormal\">Bonne journée,<o:p></o:p></p>{empty}",
        report(cell)
    ));
    assert_eq!(laid(&html), ["Voici le relevé.", "", "<table>", "", "Bonne journée,"]);
    let two = word_doc(&format!("{}{empty}{empty}{}", report(cell), report(cell)));
    assert_eq!(laid(&two), ["<table>", "", "", "<table>"]);
}

/// An empty paragraph at the end of a cell keeps its line, as in a browser (the row a line
/// taller), and one at its top; a run of them is a few lines at most. A cell of nothing but
/// empty paragraphs (a newsletter's spacer) still takes no room.
#[test]
fn an_empty_paragraph_ending_a_cell_keeps_its_line() {
    let empty = "<p class=\"MsoNormal\"><o:p>&nbsp;</o:p></p>";
    let ending = format!("<p class=\"MsoNormal\">Client A<o:p></o:p></p>{empty}");
    assert_eq!(cells(&word_table("", &ending))[0][0], ["Client A", ""]);
    let top = format!("{empty}<p class=\"MsoNormal\">Client B<o:p></o:p></p>");
    assert_eq!(cells(&word_table("", &top))[0][0], ["", "Client B"]);
    let many = format!("<p class=\"MsoNormal\">Client C<o:p></o:p></p>{}", empty.repeat(1000));
    assert_eq!(cells(&word_table("", &many))[0][0], ["Client C", "", "", "", ""]);
    let spacer = word_doc(&format!("<p class=\"MsoNormal\">Haut<o:p></o:p></p>{}", report(empty)));
    let rows = cells(&spacer);
    assert!(rows.iter().flatten().all(|c| c.iter().all(|l| !l.is_empty())), "a spacer takes no room: {rows:?}");
}

/// A flexbox row that wraps is a row of boxes when one of them is a box (a card), wrapping as a
/// browser does ([`Table::wrap`]); of pictures, words and links alone, it's a line of text, which
/// wraps as such (a forge's avatar beside its words); one that doesn't wrap is a row as before.
#[test]
fn a_flexbox_row_that_wraps_is_a_row_of_boxes_that_wraps() {
    let cards = html_layout(
        r#"<div style="display:flex; flex-wrap:wrap"><div style="width:220px">One</div><div style="width:220px">Two</div><div>Three</div></div>"#,
    );
    let Some(Block::Table(t)) = cards.first() else { panic!("{cards:?}") };
    assert!(t.wrap, "{t:?}");
    assert_eq!(t.rows.iter().map(Vec::len).collect::<Vec<_>>(), [3], "one row, wrapped as it's drawn");
    assert_eq!(t.rows[0][0].width, Some(Width::Px(220)));
    let words = html_layout(
        r#"<div style="display:flex; flex-wrap:wrap; align-items:center"><img src="https://avatars.forge.example/u/1" width="20" height="20"><strong>sam-k</strong><a href="https://forge.example/i/7">(app#7)</a></div>"#,
    );
    assert!(words.is_empty(), "a line of text: {words:?}");
    let row = html_layout(r#"<div style="display:flex"><div style="width:30%">Left</div><div>Right</div></div>"#);
    assert!(matches!(row.first(), Some(Block::Table(t)) if !t.wrap && t.rows[0].len() == 2), "{row:?}");
}
