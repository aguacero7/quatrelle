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
