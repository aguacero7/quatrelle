// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! The lines between a table's cells: where its borders collapse (`border-collapse: collapse`),
//! two cells side by side or one over the other share one line, as a browser draws it. Each
//! drew its own, and a line between them was twice as thick as the table's others.

use super::*;

/// The tables in `blocks`, at any depth.
fn tables(blocks: &[Block]) -> Vec<&Table> {
    let mut out = Vec::new();
    fn walk<'a>(bs: &'a [Block], out: &mut Vec<&'a Table>) {
        for b in bs {
            if let Block::Table(t) = b {
                out.push(t);
                for row in &t.rows {
                    for c in row {
                        walk(&c.blocks, out);
                    }
                }
            }
        }
    }
    walk(blocks, &mut out);
    out
}

/// The grid of a table's cells' lines: `[top, right, bottom, left]` widths, 0 for none.
fn grid(html: &str) -> Vec<Vec<[u8; 4]>> {
    let b = html_layout(html);
    let t = tables(&b).into_iter().find(|t| t.rows.iter().flatten().any(|c| !c.borders.is_none()));
    let t = t.unwrap_or_else(|| panic!("a table with lines: {b:?}"));
    t.rows
        .iter()
        .map(|r| {
            r.iter()
                .map(|c| {
                    let e = c.borders;
                    [e.top, e.right, e.bottom, e.left].map(|l| l.map_or(0, |l| l.width))
                })
                .collect()
        })
        .collect()
}

const CELL: &str = "border:1px solid #444";

/// Every cell with a line all round, the borders collapsing (a table copied in a browser, or one
/// Quatrelle writes): one line where two meet, the one above or to the left.
#[test]
fn cells_in_a_collapsed_table_share_their_lines() {
    let html = format!(
        r#"<table style="border-collapse:collapse"><tr><td style="{CELL}">A</td><td style="{CELL}">B</td></tr><tr><td style="{CELL}">C</td><td style="{CELL}">D</td></tr></table>"#
    );
    assert_eq!(grid(&html), vec![vec![[1, 1, 1, 1], [1, 1, 1, 0]], vec![[0, 1, 1, 1], [0, 1, 1, 0]]]);
}

/// Cells apart (`cellspacing`, or none said): each keeps its lines, as a browser draws them, even
/// with no room between (LibreOffice's tables: their lines are two wide in a browser too).
#[test]
fn cells_apart_keep_their_own_lines() {
    for table in [r#"<table cellspacing="0">"#, "<table>"] {
        let html = format!(r#"{table}<tr><td style="{CELL}">A</td><td style="{CELL}">B</td></tr></table>"#);
        assert_eq!(grid(&html), vec![vec![[1, 1, 1, 1], [1, 1, 1, 1]]], "{table}");
    }
}

/// Of two lines that meet, the wider is the one drawn; a cell's side with no line of its own
/// keeps its neighbour's.
#[test]
fn the_wider_of_two_lines_is_drawn() {
    let html = r#"<table style="border-collapse:collapse"><tr>
        <td style="border:1px solid #444">A</td><td style="border:3px solid #000">B</td><td style="border-right:1px solid #444">C</td>
    </tr></table>"#;
    assert_eq!(grid(html), vec![vec![[1, 0, 1, 1], [3, 3, 3, 3], [0, 1, 0, 0]]]);
}

/// A cell across two columns under two cells: its top is theirs when both have a line along their
/// bottom; when only one does, it keeps its own (a line can't be drawn in part).
#[test]
fn a_merged_cell_shares_its_top_with_the_cells_over_it() {
    let row = |cells: &str| format!("<tr>{cells}</tr>");
    let two = format!(r#"<td style="{CELL}">A</td><td style="{CELL}">B</td>"#);
    let merged = format!(r#"<td colspan="2" style="{CELL}">Total</td>"#);
    let html = format!(r#"<table style="border-collapse:collapse">{}{}</table>"#, row(&two), row(&merged));
    assert_eq!(grid(&html)[1], vec![[0, 1, 1, 1]]);
    let half = format!(r#"<td style="{CELL}">A</td><td>B</td>"#);
    let html = format!(r#"<table style="border-collapse:collapse">{}{}</table>"#, row(&half), row(&merged));
    assert_eq!(grid(&html)[1], vec![[1, 1, 1, 1]]);
}

/// A table written collapsed, as Quatrelle writes one, has each line two cells share once: a
/// table of `border=1` (each cell lined all round) read again is the same, and drawn as sent.
#[test]
fn a_pasted_tables_shared_lines_are_written_once() {
    let b = html_layout(r#"<table border="1" style="border-collapse:collapse"><tr><td>A</td><td>B</td></tr><tr><td>C</td><td>D</td></tr></table>"#);
    let code = to_html(&b, &mut |n| format!("t{n}"));
    // The cells' lines only (the table's own edge is one more of each).
    let cells = code.split_once("<tr>").map(|(_, rest)| rest).unwrap_or(code.as_str());
    assert_eq!(cells.matches("border-left:").count(), 2, "the first column's: {code}");
    assert_eq!(cells.matches("border-top:").count(), 2, "the first row's: {code}");
    assert_eq!(cells.matches("border-right:").count(), 4, "{code}");
    let again = html_layout(&code);
    assert_eq!(to_html(&again, &mut |n| format!("t{n}")), code);
}
