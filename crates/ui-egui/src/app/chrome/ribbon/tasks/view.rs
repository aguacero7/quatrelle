// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Tasks' View tab: the list's views (Current view, each list its own), the list arranged by categories, start date, due date, folder, type or
//! importance (kept per list, `task.view`), the other way round, its groups folded or opened;
//! then the layout and the windows every module has. The Prioritized view orders by importance
//! whatever the arrangement, as it says.

use quatrelle_engine::model::pim::tasks::{TaskArrange, TaskView};

use super::*;

/// View: Current view, Arrangement, Layout and Window.
pub(crate) fn view(s: &Session, st: &mut UiState, ui: &mut Ui, groups: &mut widgets::Groups, acts: &mut Vec<Action>) {
    let t = st.tokens;
    views::current_view(s, st, ui, quatrelle_engine::ViewModule::Tasks, acts);
    groups.end(ui, &t, "Current view");
    let list = crate::tasks::list_id_shown(st);
    let (view, arrange) = s.task_view(&list);
    let icon = |a: TaskArrange| match a {
        TaskArrange::Categories => Icon::Tag,
        TaskArrange::StartDate => Icon::Clock,
        TaskArrange::DueDate => Icon::Calendar,
        TaskArrange::Folder => Icon::Folder,
        TaskArrange::Type => Icon::ListBullet,
        TaskArrange::Importance => Icon::Important,
    };
    let prioritized = view == TaskView::Prioritized;
    let mut pick = |ui: &mut Ui, a: TaskArrange| {
        let r = ui.add_enabled_ui(!prioritized, |ui| widgets::small_toggle(ui, icon(a), a.label(), &t, arrange == a && !prioritized)).inner;
        if r.on_disabled_hover_text(tl!("The Prioritized view is by importance")).clicked() {
            acts.push(Action::Run("task.view", json!({"list": list, "arrange": a.code()})));
        }
    };
    widgets::small_stack(ui, |ui| {
        pick(ui, TaskArrange::Categories);
        pick(ui, TaskArrange::StartDate);
        pick(ui, TaskArrange::DueDate);
    });
    widgets::small_stack(ui, |ui| {
        pick(ui, TaskArrange::Folder);
        pick(ui, TaskArrange::Type);
        pick(ui, TaskArrange::Importance);
    });
    let reversed = s.task_reversed(&list);
    widgets::small_stack(ui, |ui| {
        if widgets::small_toggle(ui, Icon::ChevronUp, "Reverse sort", &t, reversed).clicked() {
            acts.push(Action::Run("task.view", json!({"list": list, "reverse": !reversed})));
        }
        let (headings, picked) = crate::tasks::shown_headings(s, st);
        let headed = !headings.is_empty();
        let r = widgets::small_button(ui, Icon::ChevronDown, "Expand/Collapse", &t, headed);
        let r = if headed { r } else { r.on_disabled_hover_text(tl!("The list has no groups as it's arranged")) };
        egui::Popup::menu(&r).show(|ui| expand_collapse_menu(ui, st, &headings, picked));
    });
    groups.end(ui, &t, "Arrangement");
    shared::layout(s, st, ui, acts);
    groups.end(ui, &t, "Layout");
    shared::window(s, st, ui, acts);
    groups.last(ui, &t, "Window");
}

/// Expand/Collapse: the group of the row picked (`heading`), or every group of the list.
fn expand_collapse_menu(ui: &mut Ui, st: &mut UiState, headings: &[String], heading: Option<String>) {
    let folded = heading.as_ref().is_some_and(|h| st.tasks.collapsed.contains(h));
    for (label, on) in [("Collapse the selected task's group", true), ("Expand the selected task's group", false)] {
        if ui.add_enabled(heading.is_some() && folded != on, egui::Button::new(tl!(label))).clicked()
            && let Some(h) = &heading
        {
            if on {
                st.tasks.collapsed.insert(h.clone());
            } else {
                st.tasks.collapsed.remove(h);
            }
            ui.close();
        }
    }
    ui.separator();
    if ui.button(tl!("Collapse every group")).clicked() {
        st.tasks.collapsed.extend(headings.iter().cloned());
        ui.close();
    }
    if ui.button(tl!("Expand every group")).clicked() {
        st.tasks.collapsed.clear();
        ui.close();
    }
}
