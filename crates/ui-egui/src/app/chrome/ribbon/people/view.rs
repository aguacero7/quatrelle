// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! People's View tab: the List view arranged by categories, company or location (under their
//! headings), the other way round, its columns; then the layout and the windows every module
//! has. An arrangement picked from another view shows the List view.

use crate::people::Column;

use super::*;

/// View: Arrangement, Layout and Window.
pub(crate) fn view(s: &Session, st: &mut UiState, ui: &mut Ui, groups: &mut widgets::Groups, acts: &mut Vec<Action>) {
    let t = st.tokens;
    widgets::small_stack(ui, |ui| {
        for (col, icon) in [(Column::Categories, Icon::Tag), (Column::Company, Icon::People), (Column::Location, Icon::Location)] {
            let on = st.people_view == crate::people::PeopleView::Phone && st.people_list.sort == Some(col);
            if widgets::small_toggle(ui, icon, col.label(), &t, on).clicked() {
                // Picked again: by name, as before.
                st.people_list.sort = if on { None } else { Some(col) };
                st.people_list.descending = false;
                st.people_view = crate::people::PeopleView::Phone;
                if !on && !st.people_list.columns.contains(&col) {
                    crate::people::show_column(&mut st.people_list, col);
                }
            }
        }
    });
    widgets::small_stack(ui, |ui| {
        let list = st.people_view == crate::people::PeopleView::Phone;
        let r = ui.add_enabled_ui(list, |ui| widgets::small_toggle(ui, Icon::ChevronUp, "Reverse sort", &t, st.people_list.descending)).inner;
        if r.on_disabled_hover_text(tl!("In the List view")).clicked() {
            st.people_list.descending = !st.people_list.descending;
        }
        let r = widgets::small_button(ui, Icon::Plus, "Add columns", &t, list);
        let r = if list { r } else { r.on_disabled_hover_text(tl!("In the List view")) };
        egui::Popup::menu(&r)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| crate::people::column_menu(ui, &mut st.people_list));
    });
    groups.end(ui, &t, "Arrangement");
    shared::layout(s, st, ui, acts);
    groups.end(ui, &t, "Layout");
    shared::window(s, st, ui, acts);
    groups.last(ui, &t, "Window");
}
