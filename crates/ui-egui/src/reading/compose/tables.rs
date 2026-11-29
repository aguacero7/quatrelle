// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! Tables pasted into the message being written (issue #268): drawn where their text stands,
//! as the reading pane draws them, so what's written looks as it goes. The text stays in the
//! message, unseen under the table ([`rich_edit::TableCard`]'s letters are laid out too small to
//! see): what's sent as text, and every place in the text, are what they were. Backspace after a
//! table takes it out whole; a table whose text is changed (Undo past it) is that text.

use quatrelle_engine::Compose;

use super::*;

/// After the editor: each table drawn in the room the editor kept for it (issue #268), as the
/// reading pane draws it, on a light page in the dark theme (a header's yellow under the dark
/// theme's white text didn't show).
pub(super) fn draw(s: &Session, st: &mut UiState, ui: &mut Ui, ed: &mut rich_edit::Editor, c: &Compose) {
    let rects = std::mem::take(&mut ed.table_rects);
    let t = st.tokens;
    for (index, rect) in rects {
        let (Some(card), Some(table)) = (ed.tables.iter().find(|k| k.index == index).cloned(), c.tables.get(index)) else { continue };
        // On a light page, as it will be read: a table's colours are for one.
        let page = if t.dark { theme::Tokens::light() } else { t };
        if t.dark {
            ui.painter().rect_filled(Rect::from_min_size(rect.min, card.size.unwrap_or(vec2(480.0, 120.0))).expand(4.0), 4.0, page.surface);
        }
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        // Within its room: drawn before its size is known, it isn't over the text under it.
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        if t.dark {
            let v = child.visuals_mut();
            v.override_text_color = Some(page.text);
            v.hyperlink_color = page.accent;
            v.widgets.noninteractive.fg_stroke.color = page.text;
        }
        st.tokens = page;
        crate::reading::html_preview(s, st, &mut child, &table.code, &c.inline);
        st.tokens = t;
        let drawn = child.min_rect().size();
        // One thing in the text: a click puts the cursor after it.
        let over = ui
            .interact(Rect::from_min_size(rect.min, drawn), egui::Id::unique(("table-card", c.id, index)), egui::Sense::click())
            .on_hover_text(tl!("A table, as it will be sent. Backspace after it takes it out."));
        if over.clicked() && !c.sending {
            ed.refocus = Some(card.range.end..card.range.end);
        }
        let size = vec2(drawn.x.clamp(1.0, rect.width().max(1.0)), drawn.y.clamp(1.0, 8000.0));
        // Its room is its size from the next frame on.
        if card.size.is_none_or(|was| (was - size).length() > 0.5) {
            ui.ctx().request_repaint();
        }
        ed.table_sizes_mut().insert(card.stamp, size);
    }
}
