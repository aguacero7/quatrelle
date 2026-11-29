// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! People's View tab: its views (Current view); the List view arranged by categories, company or
//! location (under their headings), the other way round, its columns; then the layout and the
//! windows every module has. An arrangement picked from another view shows the List view. Each
//! goes through `contacts.view`, the look kept in the preferences.

use crate::people::{Column, PeopleView};

use super::*;

/// View: Current view, Arrangement, Layout and Window.
pub(crate) fn view(s: &Session, st: &mut UiState, ui: &mut Ui, groups: &mut widgets::Groups, acts: &mut Vec<Action>) {
    let t = st.tokens;
    views::current_view(s, st, ui, quatrelle_engine::ViewModule::People, acts);
    groups.end(ui, &t, "Current view");
    let look = &s.prefs.people_list;
    let list = s.prefs.people_view == PeopleView::Phone;
    widgets::small_stack(ui, |ui| {
        for (col, icon) in [(Column::Categories, Icon::Tag), (Column::Company, Icon::People), (Column::Location, Icon::Location)] {
            let on = list && look.sort == Some(col);
            if widgets::small_toggle(ui, icon, col.label(), &t, on).clicked() {
                // Picked again: by name, as before; else the List view by it, its column shown.
                let mut p = json!({"view": PeopleView::Phone.code(), "sort": if on { Value::Null } else { json!(col.code()) }, "descending": false});
                if !on {
                    p["column"] = json!(col.code());
                    p["on"] = json!(true);
                }
                acts.push(Action::Run("contacts.view", p));
            }
        }
    });
    widgets::small_stack(ui, |ui| {
        let r = ui.add_enabled_ui(list, |ui| widgets::small_toggle(ui, Icon::ChevronUp, "Reverse sort", &t, look.descending)).inner;
        if r.on_disabled_hover_text(tl!("In the List view")).clicked() {
            acts.push(Action::Run("contacts.view", json!({"descending": !look.descending})));
        }
        let r = widgets::small_button(ui, Icon::Plus, "Add columns", &t, list);
        let r = if list { r } else { r.on_disabled_hover_text(tl!("In the List view")) };
        egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| crate::people::column_menu(ui, s, acts));
    });
    groups.end(ui, &t, "Arrangement");
    shared::layout(s, st, ui, acts);
    groups.end(ui, &t, "Layout");
    shared::window(s, st, ui, acts);
    groups.last(ui, &t, "Window");
}
