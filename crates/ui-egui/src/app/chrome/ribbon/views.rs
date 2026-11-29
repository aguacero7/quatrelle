// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! View › Current view, in Mail, the Calendar, People and Tasks: Change view (the module's views,
//! Quatrelle's then the person's own, the one shown ticked; the view as it is now saved under a
//! name, and the views managed), View settings (what the view shown sets, in one dialog) and
//! Reset view (one of Quatrelle's back to how it was made; greyed while it is so, and for the
//! person's, which keep each change).

use quatrelle_engine::ViewModule;

use super::*;
use crate::dialogs::{ManageViewsForm, SaveViewForm, ViewSettingsForm, nothing_to_reset, view_label, view_params};

/// Current view: Change view, View settings and Reset view. The caller ends the group.
pub(super) fn current_view(s: &Session, st: &UiState, ui: &mut Ui, m: ViewModule, acts: &mut Vec<Action>) {
    let t = st.tokens;
    // Tasks: the views of the list shown, each list its own.
    let list = if m == ViewModule::Tasks { crate::tasks::list_id_shown(st) } else { String::new() };
    let current = s.current_view(m, &list);
    let changed = s.view_changed(m, &list);
    let r = widgets::big_button(ui, Icon::Bcc, "Change view", &t, true).on_hover_text(tf!("Shown now: {view}", view = view_label(s, m, &current)));
    egui::Popup::menu(&r).show(|ui| {
        for item in s.views_of(m, &list) {
            let on = item.view.is(&current);
            let r = ui.add(egui::Button::selectable(on, view_label(s, m, &item.view)));
            let r = if on && changed { r.on_hover_text(tl!("Changed: Reset view puts back how Quatrelle made it")) } else { r };
            if r.clicked() {
                acts.push(Action::Run("view.apply", view_params(m, &list, Some(&item.view))));
                ui.close();
            }
        }
        ui.separator();
        if ui.button(tl!("Save current view as a new view…")).clicked() {
            acts.push(Action::Dialog(Dialog::SaveView(Box::new(SaveViewForm::new(m, &list)))));
            ui.close();
        }
        if ui.button(tl!("Manage views…")).clicked() {
            acts.push(Action::Dialog(Dialog::ManageViews(Box::new(ManageViewsForm::new(m, &list)))));
            ui.close();
        }
    });
    widgets::small_stack(ui, |ui| {
        if widgets::small_button(ui, Icon::Gear, "View settings", &t, true)
            .on_hover_text(tl!("Everything the view shown sets, in one place"))
            .clicked()
        {
            acts.push(Action::Dialog(Dialog::ViewSettings(Box::new(ViewSettingsForm::new(m, &list)))));
        }
        let r = widgets::small_button(ui, Icon::Undo, "Reset view", &t, changed);
        let r =
            if changed { r.on_hover_text(tl!("Back to how Quatrelle made this view")) } else { r.on_disabled_hover_text(nothing_to_reset(&current)) };
        if changed && r.clicked() {
            acts.push(Action::Run("view.reset", view_params(m, &list, None)));
        }
    });
}
