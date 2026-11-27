// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! What every module's ribbon shares: the Send / Receive tab, View's Layout and Window groups
//! (and the View tab made of them alone, where a module has nothing else to show there yet), and
//! the Search tab's Close Search for the Calendar, People and Tasks.

use super::*;

/// Send / Receive, the same in every module.
pub(super) fn send_receive(s: &Session, st: &UiState, ui: &mut Ui, groups: &mut widgets::Groups, acts: &mut Vec<Action>) {
    let t = st.tokens;
    let enabled = |id: &str| can_run(s, id);
    if widgets::big_button(ui, Icon::Sync, "Send / Receive all folders", &t, enabled("mail.sync")).on_hover_text("F9").clicked() {
        acts.push(Action::Run("mail.sync", json!({})));
    }
    // Outlook's Download All: every message on this computer, to read and
    // search it away from the server.
    if widgets::big_button(ui, Icon::Storage, "Download all", &t, enabled("account.downloadAll")).clicked() {
        acts.push(Action::Run("account.downloadAll", json!({})));
    }
    if widgets::big_button(ui, Icon::Folder, "Update folder", &t, enabled("folder.sync")).on_hover_text("Shift+F9").clicked() {
        acts.push(Action::Run("folder.sync", json!({})));
    }
    if widgets::big_button(ui, Icon::Send, "Send all", &t, enabled("outbox.send") && !s.prefs.work_offline)
        .on_hover_text(tl!("Send what's waiting in the Outbox"))
        .clicked()
    {
        acts.push(Action::Run("outbox.send", json!({})));
    }
    // Working offline: no connections; mail you send waits in the Outbox.
    if st.has_files {
        groups.end(ui, &t, "Send & Receive");
        let off = s.prefs.work_offline;
        if widgets::big_toggle(ui, Icon::Away, "Work offline", &t, off)
            .on_hover_text(tl!("Close every connection: changes, mail you send and drafts wait on this computer"))
            .clicked()
        {
            acts.push(Action::Run("mail.workOffline", json!({"on": !off})));
        }
        groups.last(ui, &t, "Preferences");
    } else {
        groups.last(ui, &t, "Send & Receive");
    }
}

/// View › Layout, in every module: the folder pane (each module's side pane) shown or not; in
/// Mail, where they act, the reading pane, the message list's look, Favorites, the To-Do bar and
/// the list's narrower spacing. The caller ends the group.
pub(super) fn layout(s: &Session, st: &UiState, ui: &mut Ui, acts: &mut Vec<Action>) {
    let t = st.tokens;
    let mail = s.module == Module::Mail;
    if mail {
        // Layout: where the reading pane is, and the folder pane shown or not.
        let r = widgets::big_button(ui, Icon::Layout, "Reading pane", &t, true);
        egui::Popup::menu(&r).show(|ui| {
            for (v, label) in [(ReadingPane::Right, "Right"), (ReadingPane::Bottom, "Bottom"), (ReadingPane::Off, "Off")] {
                if ui.radio(s.prefs.reading_pane == v, tl!(label)).clicked() {
                    acts.push(Action::Run("view.readingPane", json!({"value": label.to_lowercase()})));
                    ui.close();
                }
            }
        });
        // The list as cards or a table (Automatic: a table when the reading pane
        // is at the bottom or off, as Outlook switches).
        let r = widgets::big_button(ui, Icon::ListBullet, "Message list", &t, true);
        egui::Popup::menu(&r).show(|ui| {
            use quatrelle_engine::ListLayout as L;
            for (v, label, tip) in
                [(L::Auto, "Automatic", "A table when the reading pane is at the bottom or off"), (L::Cards, "Cards", ""), (L::Table, "Table", "")]
            {
                let r = ui.radio(s.prefs.list_layout == v, tl!(label));
                let r = if tip.is_empty() { r } else { r.on_hover_text(tl!(tip)) };
                if r.clicked() {
                    acts.push(Action::Run("view.listLayout", json!({"value": v.code()})));
                    ui.close();
                }
            }
        });
    }
    if widgets::big_toggle(ui, Icon::Folder, "Folder pane", &t, !s.prefs.folder_pane_minimized).clicked() {
        acts.push(Action::Run("view.folderPane", json!({})));
    }
    if mail {
        // Favorites at the top of the folder pane, hidden or shown (from upstream cb9f01c).
        if widgets::big_toggle(ui, Icon::Star, "Favorites", &t, s.prefs.show_favorites)
            .on_hover_text(tl!("Show Favorites at the top of the folder pane"))
            .clicked()
        {
            acts.push(Action::Run("view.favorites", json!({})));
        }
        // To-Do Bar: its parts, each ticked or not, or Off, as Outlook's menu.
        let r = widgets::big_button(ui, Icon::Tasks, "To-Do bar", &t, true);
        egui::Popup::menu(&r).show(|ui| {
            let bar = s.prefs.todo_bar();
            for (label, on, part) in [("Calendar", bar.calendar, "calendar"), ("People", bar.people, "people"), ("Tasks", bar.tasks, "tasks")] {
                let mut v = on;
                if ui.checkbox(&mut v, tl!(label)).changed() {
                    let p = match part {
                        "calendar" => json!({"calendar": v}),
                        "people" => json!({"people": v}),
                        _ => json!({"tasks": v}),
                    };
                    acts.push(Action::Run("view.todoBar", p));
                }
            }
            ui.separator();
            let mut off = !bar.any();
            if ui.checkbox(&mut off, tl!("Off")).changed() && off {
                acts.push(Action::Run("view.todoBar", json!({"calendar": false, "people": false, "tasks": false})));
            }
        });
        // Narrower spacing in the list, as Outlook's.
        widgets::stack(ui, |ui| {
            let mut v = s.prefs.compact;
            if ui.checkbox(&mut v, tl!("Compact")).clicked() {
                acts.push(Action::Run("view.compact", json!({})));
            }
        });
    }
}

/// View › Window, in every module: the Reminders window shown again, the item selected opened in
/// a window of its own where it has one (a message, an appointment, a note), and every item's
/// window closed at once. The caller ends the group.
pub(super) fn window(s: &Session, st: &mut UiState, ui: &mut Ui, acts: &mut Vec<Action>) {
    let t = st.tokens;
    // The reminders due, closed away: shown again (with none due, there's no window to show).
    let due = !st.reminders.due.is_empty();
    let r = widgets::big_button(ui, Icon::Reminder, "Reminders window", &t, due);
    let r = if due { r } else { r.on_hover_text(tl!("No reminder is due")) };
    if r.clicked() {
        st.reminders.closed.clear();
    }
    match s.module {
        Module::Mail => {
            let picked = s.focus.is_some() || !s.selection.is_empty() || s.reading.is_some();
            if widgets::big_button(ui, Icon::PopOut, "Open in new window", &t, picked).clicked() {
                acts.push(Action::Run("message.popOut", json!({})));
            }
        }
        Module::Calendar => {
            // The appointment selected in the grid, opened as a double click opens it.
            let picked = match &st.cal_pick {
                Some(crate::calendar::Pick::Item { uid, start, .. }) => Some((uid.clone(), *start)),
                _ => None,
            };
            if widgets::big_button(ui, Icon::PopOut, "Open in new window", &t, picked.is_some()).clicked()
                && let Some((uid, start)) = picked
                && let Some(pick) = st.cal_pick.clone()
            {
                let item = s.agenda(start, start.saturating_add(1)).into_iter().find(|i| i.uid == uid && pick.is(i));
                if let Some(d) = item.and_then(|i| Dialog::open_event(s, &i.uid, i.occurrence)) {
                    acts.push(Action::Dialog(d));
                }
            }
        }
        Module::Notes => {
            let note = st.note_selected.as_deref().and_then(|u| s.note(u)).cloned();
            if widgets::big_button(ui, Icon::PopOut, "Open in new window", &t, note.is_some()).clicked()
                && let Some(n) = &note
            {
                crate::notes::open(st, n);
            }
        }
        // A contact, a task or a conversation has no window of its own yet.
        Module::People | Module::Tasks | Module::Conversations => {}
    }
    let embedded = ui.ctx().embed_viewports();
    if widgets::big_button(ui, Icon::Close, "Close all items", &t, items_open(s, embedded))
        .on_hover_text(tl!("Close the windows of messages, of their sources and of messages read apart; a message being written asks first"))
        .clicked()
    {
        let closing = close_all_items(s, embedded);
        // The message asked about comes to the front, its question in it.
        for a in &closing {
            if let Action::ForCompose(id, inner) = a
                && matches!(**inner, Action::Dialog(_))
            {
                ui.ctx().send_viewport_cmd_to(egui::ViewportId::from_hash_of(("compose-window", *id)), egui::ViewportCommand::Focus);
            }
        }
        acts.extend(closing);
    }
}

/// The View tab where a module has nothing of its own there yet: Layout and Window.
pub(super) fn view(s: &Session, st: &mut UiState, ui: &mut Ui, groups: &mut widgets::Groups, acts: &mut Vec<Action>) {
    let t = st.tokens;
    layout(s, st, ui, acts);
    groups.end(ui, &t, "Layout");
    window(s, st, ui, acts);
    groups.last(ui, &t, "Window");
}

/// The Search tab of the Calendar, People and Tasks, while their box has words in it: Close
/// Search empties it, as Mail's does.
pub(super) fn close_search(s: &Session, st: &mut UiState, ui: &mut Ui, groups: &mut widgets::Groups) {
    let t = st.tokens;
    if widgets::big_button(ui, Icon::Close, "Close Search", &t, true).clicked() {
        match s.module {
            Module::Calendar => st.cal_search.query.clear(),
            Module::People => st.people_query.clear(),
            Module::Tasks => st.tasks.query.clear(),
            Module::Mail | Module::Notes | Module::Conversations => {}
        }
        st.tab = RibbonTab::Home;
    }
    groups.last(ui, &t, "Close");
}

/// A message being written in a window of its own (`embedded`: windows are drawn inside the
/// main one, the browser's, where a message is written in the reading pane instead), and not on
/// its way out.
fn in_its_window(c: &quatrelle_engine::Compose, embedded: bool) -> bool {
    c.window && !embedded && !c.sending
}

/// Whether Close all items has anything to close.
fn items_open(s: &Session, embedded: bool) -> bool {
    !s.windows.is_empty() || !s.sources.is_empty() || !s.loose.is_empty() || s.all_composes().any(|c| in_its_window(c, embedded))
}

/// What Close all items does: every message's window, every source's and every message read
/// apart closed; each message being written in a window of its own closed as its window's close
/// does: with nothing written in it, at once; written, the first one is asked about (Want to save
/// your changes?) in its window, and the others stay open, to close one at a time. None is ever
/// dropped without a word. Appointments' and notes' windows stay: what's typed in them isn't
/// asked about as they close.
pub(crate) fn close_all_items(s: &Session, embedded: bool) -> Vec<Action> {
    let mut out: Vec<Action> = Vec::new();
    out.extend(s.windows.iter().map(|w| Action::Run("message.closeWindow", json!({"key": w.key.to_id()}))));
    out.extend(s.sources.iter().map(|v| Action::Run("message.closeSource", json!({"key": v.key.to_id()}))));
    out.extend(s.loose.iter().map(|l| Action::Run("loose.close", json!({"key": l.key.to_id()}))));
    let windowed: Vec<&quatrelle_engine::Compose> = s.all_composes().filter(|c| in_its_window(c, embedded)).collect();
    let (written, blank): (Vec<_>, Vec<_>) = windowed.into_iter().partition(|c| s.written(c));
    out.extend(blank.iter().map(|c| Action::ForCompose(c.id, Box::new(Action::Run("compose.close", json!({"save": false}))))));
    // Asked last, so the message asked about is the one acted on once the others are closed.
    if let Some(c) = written.first() {
        out.push(Action::ForCompose(c.id, Box::new(Action::Dialog(Dialog::SaveChanges))));
    }
    out
}
