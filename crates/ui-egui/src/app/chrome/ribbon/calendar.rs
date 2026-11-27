// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! The Calendar's ribbon: Home, and Folder (calendars and calendar groups made, renamed or
//! deleted with the dialogs of the side pane's right-click menu).

use quatrelle_engine::model::pim::{CalendarInfo, teams::one_line};

use super::*;

/// Home: a new event, today, the view (day to month), and the calendars side by side or added.
pub(super) fn home(s: &Session, st: &UiState, ui: &mut Ui, groups: &mut widgets::Groups, acts: &mut Vec<Action>) {
    let t = st.tokens;
    if widgets::big_accent(ui, Icon::Calendar, "New event", &t, !s.accounts.is_empty()).clicked() {
        acts.push(Action::Dialog(Dialog::new_event(s, None)));
    }
    groups.end(ui, &t, "New");
    if widgets::big_button(ui, Icon::CalendarToday, "Today", &t, true).clicked() {
        acts.push(Action::Run("calendar.goto", json!({"date": "today"})));
    }
    groups.end(ui, &t, "Go to");
    for (mode, icon, label, code) in [
        (CalMode::Day, Icon::CalendarDay, "Day", "day"),
        (CalMode::WorkWeek, Icon::CalendarWorkWeek, "Work week", "workWeek"),
        (CalMode::Week, Icon::CalendarWeek, "Week", "week"),
        (CalMode::Month, Icon::CalendarMonth, "Month", "month"),
    ] {
        // The view shown stays lit, as Outlook's.
        let r = widgets::big_toggle(ui, icon, label, &t, s.cal_mode == mode);
        if r.clicked() {
            acts.push(Action::Run("calendar.view", json!({"mode": code})));
        }
    }
    // Each calendar in a column of its own (Outlook's side by side), or together;
    // and Outlook's Add Calendar: someone's shared with an Exchange account (From
    // Address Book), or one published at a link (From Internet, issue #7).
    let several = s.pim.values().map(|p| p.calendars.len()).sum::<usize>() > 1;
    let exchange = s.accounts.iter().any(|a| a.config.graph.is_some() || a.config.ews.is_some());
    if several || !s.accounts.is_empty() {
        groups.end(ui, &t, "Arrange");
        if !s.accounts.is_empty() {
            let r = widgets::big_button(ui, Icon::CalendarAdd, "Add calendar", &t, true);
            egui::Popup::menu(&r).show(|ui| {
                if exchange
                    && ui.button(tl!("From address book…")).on_hover_text(tl!("Open someone's calendar shared with you in Exchange")).clicked()
                {
                    acts.push(Action::Dialog(Dialog::open_calendars()));
                    ui.close();
                }
                if ui.button(tl!("From the Internet…")).clicked() {
                    acts.push(Action::Dialog(Dialog::SubscribeCalendar { url: String::new(), name: String::new(), error: None }));
                    ui.close();
                }
            });
        }
        if several && widgets::big_toggle(ui, Icon::Calendar, "Side by side", &t, s.prefs.calendars_side_by_side).clicked() {
            acts.push(Action::Run("calendar.sideBySide", json!({})));
        }
        groups.last(ui, &t, "Manage calendars");
    } else {
        groups.last(ui, &t, "Arrange");
    }
}

/// Folder: a calendar or a calendar group made in an account, an account's own calendar renamed
/// or deleted, where its server allows it, as the side pane's right-click menu does (the same
/// dialogs). An account to choose when several can.
pub(super) fn folder(s: &Session, st: &UiState, ui: &mut Ui, groups: &mut widgets::Groups, acts: &mut Vec<Action>) {
    let t = st.tokens;
    let accounts: Vec<&quatrelle_engine::AccountState> = s.accounts.iter().filter(|a| s.pim.contains_key(&a.config.id)).collect();
    let makes: Vec<&str> = accounts.iter().filter(|a| s.calendar_change(&a.config.id, None).is_ok()).map(|a| a.config.id.as_str()).collect();
    let r = widgets::big_button(ui, Icon::CalendarAdd, "New calendar", &t, !makes.is_empty());
    let r = match accounts.first().and_then(|a| s.calendar_change(&a.config.id, None).err()) {
        Some(why) if makes.is_empty() => r.on_hover_text(crate::calendar::refusal_text(why)),
        _ => r,
    };
    in_account(s, &r, &makes, acts, Dialog::new_calendar);
    let grouped: Vec<&str> = accounts.iter().filter(|a| s.calendar_groups_change(&a.config.id).is_ok()).map(|a| a.config.id.as_str()).collect();
    let r = widgets::big_button(ui, Icon::CalendarAdd, "New calendar group", &t, !grouped.is_empty());
    let r = match accounts.first().and_then(|a| s.calendar_groups_change(&a.config.id).err()) {
        Some(why) if grouped.is_empty() => r.on_hover_text(crate::calendar::group_refusal_text(why)),
        _ => r,
    };
    in_account(s, &r, &grouped, acts, Dialog::new_calendar_group);
    groups.end(ui, &t, "New");
    // The calendars that can be changed: each account's own, but its main one.
    let own: Vec<(&str, &CalendarInfo)> = accounts
        .iter()
        .flat_map(|a| s.pim.get(&a.config.id).into_iter().flat_map(move |p| p.calendars.iter().map(move |c| (a.config.id.as_str(), c))))
        .filter(|(a, c)| s.calendar_change(a, Some(&c.id)).is_ok())
        .collect();
    for (icon, label, rename) in [(Icon::Rename, "Rename calendar", true), (Icon::Delete, "Delete calendar", false)] {
        let r = widgets::big_button(ui, icon, label, &t, !own.is_empty());
        egui::Popup::menu(&r).show(|ui| {
            for (account, c) in &own {
                let name = one_line(&c.name);
                let name = match s.account(account) {
                    Some(a) if accounts.len() > 1 => format!("{name} ({})", a.config.email),
                    _ => name,
                };
                if ui.button(name).clicked() {
                    acts.push(Action::Dialog(if rename { Dialog::rename_calendar(account, c) } else { Dialog::delete_calendar(account, c) }));
                    ui.close();
                }
            }
        });
    }
    groups.last(ui, &t, "Actions");
}

/// What a button does in one account of `ids`: at once when there's one, else from a menu of
/// them by their address.
fn in_account(s: &Session, r: &egui::Response, ids: &[&str], acts: &mut Vec<Action>, dialog: fn(&str) -> Dialog) {
    if let [one] = ids {
        if r.clicked() {
            acts.push(Action::Dialog(dialog(one)));
        }
        return;
    }
    egui::Popup::menu(r).show(|ui| {
        for id in ids {
            let email = s.account(id).map_or(*id, |a| a.config.email.as_str());
            if ui.button(email).clicked() {
                acts.push(Action::Dialog(dialog(id)));
                ui.close();
            }
        }
    });
}
