// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! The Calendar's Folder tab: a calendar or a calendar group made in an account, an account's own
//! calendar renamed, moved to another group or deleted where its server allows it (the side
//! pane's dialogs), a calendar's appointments copied into another, a calendar opened, and a
//! calendar's properties. Each greyed, with why, where it can't be done.

use super::*;

/// Folder: New, Actions (rename, copy, move, delete), Open, Properties.
pub(crate) fn folder(s: &Session, st: &UiState, ui: &mut Ui, groups: &mut widgets::Groups, acts: &mut Vec<Action>) {
    let t = st.tokens;
    let accounts: Vec<&quatrelle_engine::AccountState> = s.accounts.iter().filter(|a| s.pim.contains_key(&a.config.id)).collect();
    let makes: Vec<&str> = accounts.iter().filter(|a| s.calendar_change(&a.config.id, None).is_ok()).map(|a| a.config.id.as_str()).collect();
    let r = widgets::big_button(ui, Icon::CalendarAdd, "New calendar", &t, !makes.is_empty());
    let r = match accounts.first().and_then(|a| s.calendar_change(&a.config.id, None).err()) {
        Some(why) if makes.is_empty() => r.on_disabled_hover_text(crate::calendar::refusal_text(why)),
        _ => r,
    };
    in_account(s, &r, &makes, acts, Dialog::new_calendar);
    let grouped: Vec<&str> = accounts.iter().filter(|a| s.calendar_groups_change(&a.config.id).is_ok()).map(|a| a.config.id.as_str()).collect();
    let r = widgets::big_button(ui, Icon::CalendarAdd, "New calendar group", &t, !grouped.is_empty());
    let r = match accounts.first().and_then(|a| s.calendar_groups_change(&a.config.id).err()) {
        Some(why) if grouped.is_empty() => r.on_disabled_hover_text(crate::calendar::group_refusal_text(why)),
        _ => r,
    };
    in_account(s, &r, &grouped, acts, Dialog::new_calendar_group);
    groups.end(ui, &t, "New");
    // The calendars that can be changed: each account's own, but its main one.
    let own: Vec<(&str, &CalendarInfo)> = listed(s).into_iter().filter(|(a, c)| s.calendar_change(a, Some(&c.id)).is_ok()).collect();
    calendar_menu(s, &t, ui, Icon::Rename, "Rename calendar", &own, None, acts, Dialog::rename_calendar);
    copy_button(s, &t, ui, acts);
    move_button(s, &t, ui, acts);
    calendar_menu(s, &t, ui, Icon::Delete, "Delete calendar", &own, None, acts, Dialog::delete_calendar);
    groups.end(ui, &t, "Actions");
    open_calendar(s, &t, ui, acts);
    groups.end(ui, &t, "Open");
    let (items, why) = permission_calendars(s);
    sharing::button(ui, &t, Icon::Lock, "Calendar permissions", &items, why, false, false, acts);
    let all = listed(s);
    calendar_menu(s, &t, ui, Icon::Info, "Calendar properties", &all, None, acts, |a, c| Dialog::CalendarProperties {
        account: a.to_string(),
        calendar: c.id.clone(),
    });
    groups.last(ui, &t, "Properties");
}

/// A large button whose menu lists `calendars` by name, a click opening `dialog` for the one
/// picked; greyed when there's none (`why` then said).
#[allow(clippy::too_many_arguments)]
fn calendar_menu(
    s: &Session,
    t: &theme::Tokens,
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    calendars: &[(&str, &CalendarInfo)],
    why: Option<&str>,
    acts: &mut Vec<Action>,
    dialog: impl Fn(&str, &CalendarInfo) -> Dialog,
) {
    let r = widgets::big_button(ui, icon, label, t, !calendars.is_empty());
    let r = match why {
        Some(why) if calendars.is_empty() => r.on_disabled_hover_text(why),
        _ => r,
    };
    egui::Popup::menu(&r).show(|ui| {
        egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
            for (account, c) in calendars {
                if ui.button(menu_name(s, account, c)).clicked() {
                    acts.push(Action::Dialog(dialog(account, c)));
                    ui.close();
                }
            }
        });
    });
}

/// Copy calendar: a calendar's appointments into another of the user's own (the dialog asks
/// which); greyed when no calendar takes copies.
fn copy_button(s: &Session, t: &theme::Tokens, ui: &mut Ui, acts: &mut Vec<Action>) {
    let all = listed(s);
    let targets = all.iter().any(|(a, c)| s.calendar_takes_copies(a, &c.id));
    let from: Vec<(&str, &CalendarInfo)> = if targets { all } else { Vec::new() };
    let why = tl!("No calendar of your own takes new appointments");
    calendar_menu(s, t, ui, Icon::Copy, "Copy calendar", &from, Some(why), acts, |a, c| Dialog::copy_calendar(s, a, c));
}

/// Move calendar: one of an account's own into another of its server's calendar groups (or back
/// to My Calendars), where the server moves calendars between groups (Exchange).
fn move_button(s: &Session, t: &theme::Tokens, ui: &mut Ui, acts: &mut Vec<Action>) {
    let movable: Vec<(&str, &CalendarInfo, Vec<String>)> = listed(s)
        .into_iter()
        .filter(|(a, c)| !c.main && s.calendar_group_move(a).is_ok() && !opened_by_address(s, a, c))
        .filter_map(|(a, c)| {
            let p = s.pim.get(a)?;
            let to: Vec<String> = p
                .calendar_groups
                .iter()
                .filter(|g| !g.eq_ignore_ascii_case(&c.group) && !p.read_only_calendar_groups.iter().any(|r| r.eq_ignore_ascii_case(g)))
                .cloned()
                .collect();
            (!to.is_empty() || !c.group.is_empty()).then_some((a, c, to))
        })
        .collect();
    let r = widgets::big_button(ui, Icon::Move, "Move calendar", t, !movable.is_empty());
    let r = if movable.is_empty() {
        let none = tl!("No calendar group to move a calendar to");
        let why = if s.accounts.iter().any(|a| s.calendar_group_move(&a.config.id).is_ok()) {
            none
        } else {
            s.accounts.iter().find_map(|a| s.calendar_group_move(&a.config.id).err()).map_or(none, crate::calendar::group_refusal_text)
        };
        r.on_disabled_hover_text(why)
    } else {
        r.on_hover_text(tl!("Into another of the server's calendar groups"))
    };
    egui::Popup::menu(&r).show(|ui| {
        for (account, c, to) in &movable {
            ui.menu_button(menu_name(s, account, c), |ui| {
                if !c.group.is_empty() && ui.button((widgets::menu_icon(Some(Icon::Calendar)), tl!("My calendars"))).clicked() {
                    acts.push(Action::Run("calendar.moveTo", json!({"account": account, "calendar": c.id, "group": ""})));
                    ui.close();
                }
                for g in to {
                    if ui.button((widgets::menu_icon(Some(Icon::Folder)), g.as_str())).clicked() {
                        acts.push(Action::Run("calendar.moveTo", json!({"account": account, "calendar": c.id, "group": g})));
                        ui.close();
                    }
                }
            });
        }
    });
}

/// Someone's calendar opened here by their address: no shortcut in the server's groups.
fn opened_by_address(s: &Session, account: &str, c: &CalendarInfo) -> bool {
    c.id.strip_prefix("shared:").is_some_and(|owner| s.pim.get(account).is_some_and(|p| p.shared.iter().any(|e| e.eq_ignore_ascii_case(owner))))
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
