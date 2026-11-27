// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! Notes' ribbon: Home (its View is the one every module shares).

use super::*;

/// Home: a new note, the one selected deleted or coloured, and how they're listed.
pub(super) fn home(s: &Session, st: &mut UiState, ui: &mut Ui, groups: &mut widgets::Groups, acts: &mut Vec<Action>) {
    let t = st.tokens;
    if widgets::big_accent(ui, Icon::Note, "New note", &t, !s.accounts.is_empty()).clicked() {
        crate::notes::new_note(acts);
    }
    groups.end(ui, &t, "New");
    // The note selected in the grid.
    let editing = st.note_selected.clone().filter(|u| s.note(u).is_some());
    if widgets::big_button(ui, Icon::Delete, "Delete", &t, editing.is_some()).clicked()
        && let Some(uid) = editing.clone()
    {
        st.note_selected = None;
        acts.push(Action::Run("note.delete", json!({"uid": uid})));
    }
    // The note's colour, as Outlook's Categorize on a note.
    let r = widgets::big_button(ui, Icon::Tag, "Color", &t, editing.is_some());
    egui::Popup::menu(&r).show(|ui| {
        for (i, name) in crate::notes::NAMES.iter().enumerate() {
            if ui.button(tl!(name)).clicked()
                && let Some(uid) = &editing
            {
                acts.push(Action::Run("note.update", json!({"uid": uid, "color": i})));
                ui.close();
            }
        }
    });
    // How they're listed: the last changed first, A to Z, or by colour.
    groups.end(ui, &t, "Actions");
    let r = widgets::big_button(ui, Icon::ListBullet, "Arrange by", &t, true);
    egui::Popup::menu(&r).show(|ui| {
        use quatrelle_engine::NotesOrder as O;
        for (order, label, code) in [(O::Modified, "Last changed", "modified"), (O::Title, "Title (A to Z)", "title"), (O::Color, "Color", "color")] {
            if ui.radio(s.prefs.notes_order == order, tl!(label)).clicked() {
                acts.push(Action::Run("note.arrange", json!({"by": code})));
                ui.close();
            }
        }
    });
    groups.last(ui, &t, "Arrange");
}
