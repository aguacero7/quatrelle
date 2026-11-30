// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Paragraphs with no room above or below them (`margin: 0`, as the style sheet of Word and
//! Outlook sets every `MsoNormal` paragraph) in a box of a layout, a table's cell: one line under
//! the other, as a browser draws them. The text converter parts every two paragraphs with an empty
//! line, whatever their margins; such a paragraph is handed to it as a plain block (`<div>`), which
//! it doesn't part. An empty one (`<p class=MsoNormal>&nbsp;</p>`) still makes its empty line.
//! The text outside any box flows as a message without a layout does, its paragraphs as they were.

use super::*;

impl Node {
    /// A paragraph whose margins above and below are none (`margin: 0cm`; Word's
    /// `margin-bottom: .0001pt`): the last declaration of each wins, one marked `!important`
    /// over the others, as in CSS. A paragraph that sets neither keeps a browser's margins.
    fn tight(&self) -> bool {
        if self.tag != "p" {
            return false;
        }
        let declared = crate::css::declarations(self.attr("style").unwrap_or(""));
        let (mut top, mut bottom) = (None, None);
        for d in declared.iter().filter(|d| !d.important).chain(declared.iter().filter(|d| d.important)) {
            let ws = words(&d.value.to_ascii_lowercase());
            match d.prop.as_str() {
                "margin" => {
                    if let Some([t, _, b, _]) = four(&ws) {
                        (top, bottom) = (Some(no_room(t)), Some(no_room(b)));
                    }
                }
                "margin-top" => top = ws.first().map(|w| no_room(w)),
                "margin-bottom" => bottom = ws.first().map(|w| no_room(w)),
                _ => {}
            }
        }
        top == Some(true) && bottom == Some(true)
    }
}

/// Whether a vertical margin leaves no room: a length under half a pixel, or `auto` (none above
/// or below a block).
fn no_room(w: &str) -> bool {
    w == "auto" || length_px(w).is_some_and(|px| px.abs() < 0.5)
}

/// `k` with its paragraphs of no margin ([`Node::tight`]) made plain blocks (`<div>`), as deep as
/// the layout reads (deeper, as it is).
pub(super) fn tightened(k: &Kid, depth: usize) -> Kid {
    match k {
        Kid::Text(t) => Kid::Text(t.clone()),
        Kid::El(n) if depth < MAX_DEPTH * 4 => Kid::El(Node {
            tag: if n.tight() { "div".to_string() } else { n.tag.clone() },
            attrs: n.attrs.clone(),
            kids: n.kids.iter().map(|k| tightened(k, depth + 1)).collect(),
        }),
        k => copy(k),
    }
}

#[cfg(test)]
mod tests {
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
        let apart = "<p class=\"MsoNormal\">Haut<o:p></o:p></p><p class=\"MsoNormal\"><o:p>&nbsp;</o:p></p><p class=\"MsoNormal\">Bas<br>et suite<o:p></o:p></p>";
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

    /// Outside a table the text reads as a message without one: Word's paragraphs there keep the
    /// empty line between them, as the same paragraphs do in a message without a table.
    #[test]
    fn word_paragraphs_outside_a_table_read_as_before() {
        let before = "<p class=\"MsoNormal\">Bonjour,<o:p></o:p></p><p class=\"MsoNormal\">Voici le relevé.<o:p></o:p></p>";
        let blocks = html_layout(&inline_css(&word_table(before, "<p class=\"MsoNormal\">Cellule<o:p></o:p></p>")));
        let Some(Block::Text(lines)) = blocks.first() else { panic!("text first: {blocks:?}") };
        let texts: Vec<String> = lines.iter().map(|l| l.iter().map(|s| s.text.as_str()).collect()).collect();
        assert_eq!(texts, ["Bonjour,", "", "Voici le relevé."]);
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
}
