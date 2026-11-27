// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Tasks' ribbon: Home (drawn by the Tasks pane, `panes/tasks.rs`), and Folder (the task list
//! shown).

use super::*;

/// Home: the Tasks pane's own buttons.
pub(super) fn home(s: &Session, st: &mut UiState, ui: &mut Ui, groups: &mut widgets::Groups, acts: &mut Vec<Action>) {
    crate::tasks::ribbon(s, st, ui, groups, acts);
}

/// Folder: the task list shown, chosen as in the side pane (My Tasks).
pub(super) fn folder(s: &Session, st: &mut UiState, ui: &mut Ui, groups: &mut widgets::Groups) {
    let t = st.tokens;
    let lists = s.task_lists();
    let r = widgets::big_button(ui, Icon::Tasks, "Task list", &t, lists.len() > 1);
    egui::Popup::menu(&r).show(|ui| {
        let chosen = st.tasks.list_shown().to_string();
        for list in &lists {
            if ui.radio(list.id == chosen, crate::tasks::list_name(list)).clicked() {
                st.tasks.show_list(&list.id);
                ui.close();
            }
        }
    });
    groups.last(ui, &t, "My Tasks");
}
