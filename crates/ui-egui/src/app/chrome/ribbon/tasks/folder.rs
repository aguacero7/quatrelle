// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Tasks' Folder tab: a task list made in an account, one of the account's other lists renamed
//! or deleted (always asked first), the list shown chosen, and someone else's tasks (greyed: not
//! read yet). Each greyed, with why, where it can't be done.

use quatrelle_engine::TaskList;

use super::*;

/// Folder: New, Actions (rename, delete), Task lists (the one shown), Share (another's tasks).
pub(crate) fn folder(s: &Session, st: &mut UiState, ui: &mut Ui, groups: &mut widgets::Groups, acts: &mut Vec<Action>) {
    let t = st.tokens;
    let accounts: Vec<&quatrelle_engine::AccountState> = s.accounts.iter().collect();
    let makes: Vec<&quatrelle_engine::AccountState> = accounts.iter().copied().filter(|a| s.task_list_create_refused(&a.config.id).is_ok()).collect();
    let r = widgets::big_button(ui, Icon::Tasks, "New task list", &t, !makes.is_empty());
    let r = match accounts.first().map(|a| s.task_list_create_refused(&a.config.id)) {
        Some(Err(why)) if makes.is_empty() => r.on_disabled_hover_text(tl!(why.reason())),
        None => r.on_disabled_hover_text(tl!(quatrelle_engine::TaskListRefusal::NoAccount.reason())),
        _ => r,
    };
    match makes.as_slice() {
        [one] => {
            if r.clicked() {
                acts.push(Action::Dialog(Dialog::new_task_list(&one.config.id)));
            }
        }
        several => {
            egui::Popup::menu(&r).show(|ui| {
                for a in several {
                    if ui.button(a.config.email.as_str()).clicked() {
                        acts.push(Action::Dialog(Dialog::new_task_list(&a.config.id)));
                        ui.close();
                    }
                }
            });
        }
    }
    groups.end(ui, &t, "New");
    let lists = s.task_lists();
    let own: Vec<&TaskList> = lists.iter().filter(|l| s.task_list_change(&l.id).is_ok()).collect();
    let why = tl!("Only the lists you made: not an account's own, the To-Do List, the online archive's or a shared mailbox's");
    list_menu(s, &t, ui, Icon::Rename, "Rename task list", &own, why, acts, |_, l| Dialog::rename_task_list(l));
    list_menu(s, &t, ui, Icon::Delete, "Delete task list", &own, why, acts, Dialog::delete_task_list);
    groups.end(ui, &t, "Actions");
    shown_list(s, st, ui);
    groups.end(ui, &t, "Task lists");
    // Someone else's Tasks folder is a reader of their mailbox Quatrelle hasn't yet: it comes with
    // the sharing of folders. (A shared mailbox opened in the account is listed under My Tasks.)
    let r = widgets::big_button(ui, Icon::SharedMailbox, "Open shared tasks", &t, false);
    r.on_disabled_hover_text(tl!("Opening someone else's tasks comes with the sharing of folders, in a later version"));
    groups.last(ui, &t, "Share");
}

/// A large button whose menu lists `lists` by name, a click opening `dialog` for the one picked;
/// greyed when there's none (`why` then said).
#[allow(clippy::too_many_arguments)]
fn list_menu(
    s: &Session,
    t: &theme::Tokens,
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    lists: &[&TaskList],
    why: &str,
    acts: &mut Vec<Action>,
    dialog: impl Fn(&Session, &TaskList) -> Dialog,
) {
    let r = widgets::big_button(ui, icon, label, t, !lists.is_empty());
    let r = if lists.is_empty() { r.on_disabled_hover_text(why) } else { r };
    egui::Popup::menu(&r).show(|ui| {
        egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
            for l in lists {
                if ui.button(crate::tasks::list_label(s, l)).clicked() {
                    acts.push(Action::Dialog(dialog(s, l)));
                    ui.close();
                }
            }
        });
    });
}

/// The list shown, as a click in the side pane chooses it (My Tasks).
fn shown_list(s: &Session, st: &mut UiState, ui: &mut Ui) {
    let t = st.tokens;
    let lists = s.task_lists();
    let r = widgets::big_button(ui, Icon::ListBullet, "Task list", &t, lists.len() > 1);
    egui::Popup::menu(&r).show(|ui| {
        egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
            let chosen = st.tasks.list_shown().to_string();
            for list in &lists {
                if ui.radio(list.id == chosen, crate::tasks::list_label(s, list)).clicked() {
                    st.tasks.show_list(&list.id);
                    ui.close();
                }
            }
        });
    });
}
