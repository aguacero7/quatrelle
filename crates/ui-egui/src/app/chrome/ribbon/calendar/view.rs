// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! The Calendar's View tab: its views (Current view), the arrangement (Day to Month), the time scale, the calendars
//! overlaid or side by side, only the working hours or the whole day; a calendar's colour; the
//! tasks due under the days with the common Layout; and the common Window group.

use quatrelle_engine::{TIME_SCALES, time_of_day_text};

use super::*;

/// View: Current view, Arrangement, Color, Layout and Window.
pub(crate) fn view(s: &Session, st: &mut UiState, ui: &mut Ui, groups: &mut widgets::Groups, acts: &mut Vec<Action>) {
    let t = st.tokens;
    views::current_view(s, st, ui, quatrelle_engine::ViewModule::Calendar, acts);
    groups.end(ui, &t, "Current view");
    // Too narrow a window draws the last groups compact, then folds them, from the right, as
    // Outlook's (Current view stays as it is).
    groups.fold(ui, &t, "Arrangement", Icon::CalendarWeek, |ui| arrangement_and_scale(s, &t, ui, acts));
    groups.end(ui, &t, "Arrangement");
    groups.fold(ui, &t, "Color", Icon::Color, |ui| color(s, &t, ui, acts));
    groups.end(ui, &t, "Color");
    groups.fold(ui, &t, "Layout", Icon::Layout, |ui| {
        let look = &s.prefs.calendar_look;
        if widgets::big_toggle(ui, Icon::Tasks, "Daily task list", &t, look.daily_tasks)
            .on_hover_text(tl!("The tasks and flagged mail due on each day, under it"))
            .clicked()
        {
            acts.push(Action::Run("calendar.dailyTasks", json!({"on": !look.daily_tasks})));
        }
        shared::layout(s, st, ui, acts);
    });
    groups.end(ui, &t, "Layout");
    groups.fold(ui, &t, "Window", Icon::PopOut, |ui| shared::window(s, st, ui, acts));
    groups.last(ui, &t, "Window");
}

/// Arrangement: Day to Month, then the time scale, the calendars overlaid, the working hours.
fn arrangement_and_scale(s: &Session, t: &theme::Tokens, ui: &mut Ui, acts: &mut Vec<Action>) {
    let t = *t;
    arrangement(s, &t, ui, acts);
    let look = &s.prefs.calendar_look;
    widgets::small_stack(ui, |ui| {
        // What a line of the Day and Week views stands for.
        let r = widgets::small_button(ui, Icon::Clock, "Time scale", &t, true);
        egui::Popup::menu(&r).show(|ui| {
            for m in TIME_SCALES {
                if ui.radio(look.scale() == m, tf!("{n} minutes", n = m)).clicked() {
                    acts.push(Action::Run("calendar.timeScale", json!({"minutes": m})));
                    ui.close();
                }
            }
        });
        // Overlay: every calendar together, the other way round from side by side.
        let several = s.shown_calendars().len() > 1;
        let overlaid = !s.prefs.calendars_side_by_side;
        let r = if several {
            widgets::small_toggle(ui, Icon::Restore, "Overlay", &t, overlaid)
                .on_hover_text(tl!("The calendars shown together; off, each in a column of its own"))
        } else {
            widgets::small_button(ui, Icon::Restore, "Overlay", &t, false).on_disabled_hover_text(tl!("Show two calendars or more first"))
        };
        if several && r.clicked() {
            acts.push(Action::Run("calendar.sideBySide", json!({"on": overlaid})));
        }
        // Only the working hours drawn (set in File › Options › Calendar).
        let (start, end) = look.work_hours();
        let tip = tf!("Only {start} to {end}, as set in File › Options › Calendar", start = time_of_day_text(start), end = time_of_day_text(end));
        if widgets::small_toggle(ui, Icon::Away, "Working hours", &t, look.working_hours_only).on_hover_text(tip).clicked() {
            acts.push(Action::Run("calendar.workHours", json!({"only": !look.working_hours_only})));
        }
    });
}

/// Color: a calendar's colour on this computer, as its right-click menu in the side pane sets
/// it; the palette at once when one calendar is shown, else by calendar.
fn color(s: &Session, t: &theme::Tokens, ui: &mut Ui, acts: &mut Vec<Action>) {
    let shown = s.shown_calendars();
    let r = widgets::big_button(ui, Icon::Color, "Color", t, !shown.is_empty());
    let r = if shown.is_empty() {
        r.on_disabled_hover_text(tl!("Show a calendar first"))
    } else {
        r.on_hover_text(tl!("The colour of a calendar shown, on this computer"))
    };
    egui::Popup::menu(&r).show(|ui| {
        if let [(account, id, _, _)] = shown.as_slice() {
            crate::calendar::color_menu(ui, s, account, id, acts);
            return;
        }
        for (account, id, name, _) in &shown {
            let name = if id == LOCAL { tl!("Calendar").to_string() } else { one_line(name) };
            ui.menu_button((widgets::menu_icon(Some(Icon::Calendar)), name), |ui| crate::calendar::color_menu(ui, s, account, id, acts));
        }
    });
}
