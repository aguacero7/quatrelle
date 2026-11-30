// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! UI tests: a report as Word writes one into a message (made up here, as Outlook sends them): a
//! grid of cells of set widths, bordered and padded, their content at the top of their rows, in
//! Word's paragraphs of no margin. It reads as a browser shows it.

use super::*;

/// The grid's lines, the heading row's grey and a marked row's yellow.
const LINE: [u8; 3] = [0xa3, 0xa3, 0xa3];
const HEAD: [u8; 3] = [0xae, 0xab, 0xab];
const MARKED: [u8; 3] = [0xff, 0xf2, 0xcc];
/// Each column's width as its first row sets it, and as its widest cell does (a browser's).
const WIDTHS: [u32; 7] = [120, 77, 64, 64, 132, 365, 559];
const WIDEST: [u32; 7] = [120, 79, 64, 64, 132, 365, 594];

/// The report: a heading row of grey, then rows whose cells are of very different lengths (one
/// many lines long, in a row marked yellow), one of two paragraphs, one with a line break, and
/// two cells setting a column wider than its first row does.
fn word_report() -> String {
    let cell = |col: usize, w: u32, row: usize, body: &str| {
        let border = match (row, col) {
            (0, 0) => "border:solid #A3A3A3 1.0pt;",
            (0, _) => "border:solid #A3A3A3 1.0pt;border-left:none;",
            (_, 0) => "border:solid #A3A3A3 1.0pt;border-top:none;",
            _ => "border-top:none;border-left:none;border-bottom:solid #A3A3A3 1.0pt;border-right:solid #A3A3A3 1.0pt;",
        };
        let fill = match row {
            0 => "background:#AEABAB;",
            2 => "background:#FFF2CC;",
            _ => "",
        };
        format!("<td width=\"{w}\" valign=\"top\" style=\"width:{:.2}pt;{border}{fill}padding:4.0pt 4.0pt 4.0pt 4.0pt\">{body}</td>", w as f32 * 0.75)
    };
    let p = |t: &str| format!("<p class=\"MsoNormal\">{t}<o:p></o:p></p>");
    let rows: [[String; 7]; 5] = [
        ["Date", "Heure", "Durée", "Type", "Client", "Description", "Actions"].map(|t| p(&format!("<b><span style=\"color:black\">{t}</span></b>"))),
        [
            p("29/11"),
            p("08H00"),
            p("15min"),
            p("SMS"),
            p("Client A"),
            format!("{}{}", p("Serveur web arrêté"), p("&nbsp;")),
            p("Redémarrage ==&gt; OK"),
        ],
        [
            p("29/11"),
            p("09H30"),
            p("30min"),
            p("Appel"),
            p("Client B Exemple"),
            p("Une description bien plus longue que les autres cellules de sa ligne, qui va à la ligne plusieurs fois \
               dans sa colonne avant de finir ici, bien plus bas que les autres."),
            p("Relance du service"),
        ],
        [
            p("29/11"),
            p("21H / 22H / 01H35"),
            p("10min"),
            p("SMS"),
            p("Client C"),
            format!("{}{}", p("Premier paragraphe de la cellule."), p("Second paragraphe, juste dessous.")),
            p("Ajout de volume<br>&nbsp;"),
        ],
        [p("30/11"), p("05H00"), p("5min"), p("SMS"), p("Client D"), p("Disque plein<br>sur le serveur"), p("Volume agrandi de 650 Go à 1025 Go")],
    ];
    let mut html = String::from(
        "<html><head><style><!-- p.MsoNormal, li.MsoNormal, div.MsoNormal {margin:0cm; font-size:12.0pt; font-family:\"Aptos\",sans-serif;} \
         --></style></head><body lang=\"FR\"><div class=\"WordSection1\"><p class=\"MsoNormal\">Bonjour,<o:p></o:p></p>\
         <p class=\"MsoNormal\"><o:p>&nbsp;</o:p></p>\
         <table class=\"MsoNormalTable\" border=\"1\" cellspacing=\"0\" cellpadding=\"0\" style=\"border-collapse:collapse;border:none\"><tbody>",
    );
    for (r, row) in rows.iter().enumerate() {
        html += "<tr>";
        for (c, body) in row.iter().enumerate() {
            // The widest cells of two columns, further down than their first rows.
            let w = match (r, c) {
                (3, 1) | (4, 6) => WIDEST[c],
                _ => WIDTHS[c],
            };
            html += &cell(c, w, r, body);
        }
        html += "</tr>";
    }
    html += "</tbody></table><p class=\"MsoNormal\"><o:p>&nbsp;</o:p></p><p class=\"MsoNormal\">Bonne journée<o:p></o:p></p></div></body></html>";
    html
}

/// The report open in the reading pane under the list (as wide as the window but for the
/// folders), light, in a window `size`: what it drew once settled, and the app (painted into
/// `QUATRELLE_FRAME_PNG`/`png` when that's set).
fn report_drawn(name: &str, size: (usize, usize), png: &str) -> Vec<egui::Shape> {
    use super::super::super::list::follow_up::{Textures, frame_with_size};
    let (mut a, dir) = app_with_html(name, "Relevé de garde", &word_report());
    let ctx = egui::Context::default();
    let mut tex = Textures::default();
    frame_with_size(&ctx, &mut a, &mut tex, vec![], None, size);
    let k = a.session.list.iter().find(|m| m.subject == "Relevé de garde").map(|m| m.key.clone()).unwrap();
    a.run("list.open", json!({"key": k.to_id()}));
    a.session.prefs.reading_pane = ReadingPane::Bottom;
    a.ui.dark = Some(false);
    let mut shown = Vec::new();
    for _ in 0..30 {
        shown = frame_with_size(&ctx, &mut a, &mut tex, vec![], None, size).1;
    }
    if let Some(d) = std::env::var_os("QUATRELLE_FRAME_PNG").map(std::path::PathBuf::from) {
        frame_with_size(&ctx, &mut a, &mut tex, vec![], Some(d.join(png)), size);
    }
    let _ = std::fs::remove_dir_all(dir);
    shown
}

/// The rectangles drawn in `c`.
fn filled(shapes: &[egui::Shape], c: [u8; 3]) -> Vec<egui::Rect> {
    let c = egui::Color32::from_rgb(c[0], c[1], c[2]);
    shapes.iter().filter_map(|s| if let egui::Shape::Rect(r) = s { (r.fill == c).then_some(r.rect) } else { None }).collect()
}

/// `rects` gathered by where `key` puts them (within half a pixel), in order.
fn grouped(mut rects: Vec<egui::Rect>, key: impl Fn(&egui::Rect) -> f32) -> Vec<Vec<egui::Rect>> {
    rects.sort_by(|a, b| key(a).total_cmp(&key(b)));
    let mut out: Vec<Vec<egui::Rect>> = Vec::new();
    for r in rects {
        match out.last_mut() {
            Some(g) if g.first().is_some_and(|f| (key(f) - key(&r)).abs() < 0.5) => g.push(r),
            _ => out.push(vec![r]),
        }
    }
    out
}

/// Where a text is drawn, whole (one of the message's lines).
fn text_rect(shapes: &[egui::Shape], text: &str) -> Option<egui::Rect> {
    shapes.iter().find_map(|s| match s {
        egui::Shape::Text(t) if t.galley.text() == text => Some(t.galley.rect.translate(t.pos.to_vec2())),
        _ => None,
    })
}

/// A browser's grid, as Outlook shows it: every cell of a row as tall as the row's tallest, so the
/// lines down the table go from the top of each row to its bottom, the lines across meet in one
/// line per row, and a row's colour fills each of its cells down to its bottom. Each cell's
/// content at its top (`valign="top"`) made each cell as tall as its own text: the lines down the
/// table stopped short in steps, the grid broken. The two paragraphs of one cell are one line
/// under the other (Word sets them no margin): an empty line parted them.
#[test]
fn a_word_reports_rows_are_a_grid() {
    let shown = report_drawn("word-report-grid", (3000, 2000), "word-report-grid.png");
    let texts: Vec<String> =
        shown.iter().filter_map(|s| if let egui::Shape::Text(t) = s { Some(t.galley.text().chars().take(24).collect()) } else { None }).collect();
    assert!(text_rect(&shown, "Client B Exemple").is_some(), "the report is drawn: {texts:?}");
    let lines = filled(&shown, LINE);
    let down: Vec<egui::Rect> = lines.iter().copied().filter(|r| r.width() <= 2.0 && r.height() > 2.0).collect();
    let across: Vec<egui::Rect> = lines.iter().copied().filter(|r| r.height() <= 2.0 && r.width() > 2.0).collect();
    // The lines down the table: eight in each of the five rows (one each side of the first
    // cell, one after each other), each from its row's top to its bottom.
    let rows = grouped(down, |r| r.top());
    assert_eq!(rows.len(), 5, "the lines down the table start at five tops: {rows:?}");
    for row in &rows {
        assert_eq!(row.len(), 8, "eight lines down each row: {row:?}");
        let (low, high) = row.iter().fold((f32::MAX, f32::MIN), |(a, b), r| (a.min(r.bottom()), b.max(r.bottom())));
        assert!(high - low < 0.5, "every line down a row ends at its bottom: {row:?}");
    }
    for pair in rows.windows(2) {
        let (end, next) = (pair[0][0].bottom(), pair[1][0].top());
        assert!((next - end).abs() < 1.5, "each row's lines go on from the one above's: {end} then {next}");
    }
    // The lines across: one at the heading's top and one under each row, no steps.
    let levels = grouped(across, |r| r.center().y);
    assert_eq!(levels.len(), 6, "the lines across the table, at six heights: {:?}", levels.iter().map(|g| g[0].center().y).collect::<Vec<_>>());
    // The heading's grey and the marked row's yellow fill each of their seven cells to the row's
    // bottom.
    for (colour, what) in [(HEAD, "the heading"), (MARKED, "the marked row")] {
        let fills = filled(&shown, colour);
        assert_eq!(fills.len(), 7, "{what}'s seven cells filled: {fills:?}");
        assert!(fills.iter().all(|f| (f.top() - fills[0].top()).abs() < 0.5 && (f.bottom() - fills[0].bottom()).abs() < 0.5), "{what}: {fills:?}");
    }
    let tall = text_rect(&shown, "Client B Exemple").zip(filled(&shown, MARKED).first().copied());
    assert!(tall.is_some_and(|(t, f)| f.bottom() > t.bottom() + 30.0), "the yellow goes down to the long cell's end: {tall:?}");
    // Two paragraphs of no margin: one line under the other.
    let (first, second) = (text_rect(&shown, "Premier paragraphe de la cellule."), text_rect(&shown, "Second paragraphe, juste dessous."));
    let gap = first.zip(second).map(|(a, b)| b.top() - a.bottom());
    assert!(gap.is_some_and(|g| (-0.5..1.5).contains(&g)), "no empty line between the cell's paragraphs: {gap:?} ({first:?}, {second:?})");
}
