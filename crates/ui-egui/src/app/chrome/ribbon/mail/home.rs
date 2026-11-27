// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! Mail's Home tab: new mail, deleting (Ignore and Clean up stacked beside Delete), moving (and
//! the rules), answering, Quick Steps, tags (and Exchange's policies), and finding (a contact,
//! the address book, a filter, a translation).

use super::*;

/// The most contacts Search contacts lists under its box.
const CONTACTS_LISTED: usize = 8;

/// Home: new mail, deleting, moving, answering, Quick Steps, tags and finding.
pub(crate) fn home(s: &Session, st: &mut UiState, ui: &mut Ui, groups: &mut widgets::Groups, acts: &mut Vec<Action>) {
    let t = st.tokens;
    let enabled = |id: &str| can_run(s, id);
    if widgets::big_accent(ui, Icon::NewMail, "New mail", &t, enabled("mail.new")).on_hover_text(tl!("New mail (Ctrl+N)")).clicked() {
        acts.push(Action::Run("mail.new", json!({})));
    }
    // New items of other kinds, as Outlook's New Email drop-down.
    let r = widgets::big_more(ui, "New items", &t);
    egui::Popup::menu(&r).show(|ui| {
        if ui.button(tl!("Email message")).clicked() {
            acts.push(Action::Run("mail.new", json!({})));
            ui.close();
        }
        if ui.button(tl!("Event")).clicked() {
            acts.push(Action::Dialog(Dialog::new_event(s, None)));
            ui.close();
        }
        if ui.button(tl!("Contact")).clicked() {
            acts.push(Action::Dialog(Dialog::new_contact()));
            ui.close();
        }
    });
    groups.end(ui, &t, "New");
    delete_group(s, &t, ui, acts);
    groups.end(ui, &t, "Delete");
    if widgets::big_button(ui, Icon::Move, "Move to", &t, enabled("mail.move")).on_hover_text(tl!("Move to a folder (Ctrl+Shift+V)")).clicked() {
        acts.push(Action::Dialog(Dialog::move_to()));
    }
    // Rules: one made from the sender of the message selected, or all of them, as a message's
    // own window offers them.
    let r = widgets::big_button(ui, Icon::MailRules, "Rules", &t, true);
    egui::Popup::menu(&r).show(|ui| {
        if let Some(m) = s.first_selected()
            && ui.button((widgets::menu_icon(Some(Icon::MailRules)), tl!("Create rule…"))).clicked()
        {
            // A colleague's address may be Exchange's internal one, kept as a name alone: the
            // rule goes by the name then.
            let sender = if m.from.email.trim().is_empty() { m.from.name.trim() } else { m.from.email.trim() };
            let server = s.server_kind(&m.key.account).is_some();
            acts.push(Action::Dialog(Dialog::rule_from(sender, Some(&m.key.account), server, Some(&m.key.folder))));
            ui.close();
        }
        if ui.button(tl!("Manage rules")).clicked() {
            acts.push(Action::Dialog(Dialog::Rules));
            ui.close();
        }
    });
    groups.end(ui, &t, "Move");
    for (id, icon, label, tip) in [
        ("mail.reply", Icon::Reply, "Reply", "Reply (Ctrl+R)"),
        ("mail.replyAll", Icon::ReplyAll, "Reply all", "Reply all (Ctrl+Shift+R)"),
        ("mail.forward", Icon::Forward, "Forward", "Forward (Ctrl+F)"),
    ] {
        if widgets::big_button(ui, icon, label, &t, enabled(id)).on_hover_text(tl!(tip)).clicked() {
            acts.push(Action::Run(id, json!({})));
        }
    }
    groups.end(ui, &t, "Respond");
    // Quick Steps: each done to the selection in one click (Ctrl+Shift+1…9).
    let r = widgets::big_button(ui, Icon::Steps, "Quick steps", &t, true);
    egui::Popup::menu(&r).show(|ui| quick_steps_menu(ui, s, acts));
    groups.end(ui, &t, "Quick steps");
    tags_group(s, &t, ui, acts);
    groups.end(ui, &t, "Tags");
    // Find: a contact, the address book, a filter on the list, stacked as Outlook's; a
    // translation.
    widgets::small_stack(ui, |ui| {
        find_contact(s, st, ui, acts);
        if widgets::small_button(ui, Icon::AddressBook, "Address book", &t, true)
            .on_hover_text(tl!("Everyone you've written to or heard from, your contacts and your organisation's directory"))
            .clicked()
        {
            acts.push(Action::Dialog(Dialog::AddressBook(Box::new(crate::dialogs::AddressSearch::new()))));
        }
        // Show only some mail, as Outlook's Filter Email.
        let r = widgets::small_button(ui, Icon::Funnel, "Filter", &t, true);
        egui::Popup::menu(&r).show(|ui| {
            for f in quatrelle_engine::ListFilter::EVERY {
                if ui.selectable_label(s.filter == f, tl!(f.label())).clicked() {
                    acts.push(Action::Run("list.filter", json!({"value": f.code()})));
                    ui.close();
                }
            }
        });
    });
    // Traduction, as Outlook's Find group has it: greyed out without a
    // language model in Options (the command's own `when`).
    if widgets::big_button(ui, Icon::Language, "Translate", &t, enabled("assistant.translate"))
        .on_hover_text(tl!("Ask the language model set in Options to translate this message"))
        .clicked()
    {
        acts.push(Action::Run("assistant.translate", json!({})));
    }
    groups.last(ui, &t, "Find");
}

/// Delete: Delete and its menu, Ignore and Clean up stacked beside it, Archive, Junk and its menu.
fn delete_group(s: &Session, t: &theme::Tokens, ui: &mut Ui, acts: &mut Vec<Action>) {
    let enabled = |id: &str| can_run(s, id);
    if widgets::big_button(ui, Icon::Delete, "Delete", t, enabled("mail.delete")).on_hover_text(tl!("Delete (Del)")).clicked() {
        acts.push(Action::DeleteMail { for_good: false });
    }
    let ignoring = !s.selection.is_empty() && s.selected_iter().all(|m| s.is_ignored(m));
    // Ignore the conversation and clean up, as Outlook's Delete drop-down.
    let r = widgets::big_more(ui, "More delete options", t);
    egui::Popup::menu(&r).show(|ui| {
        let label = if ignoring { "Stop ignoring the conversation" } else { "Ignore the conversation" };
        if ui
            .add_enabled(enabled("mail.ignore"), egui::Button::new(tl!(label)))
            .on_hover_text(tl!("Its messages, and replies that arrive later, go to Deleted Items"))
            .clicked()
        {
            acts.push(Action::Run("mail.ignore", json!({})));
            ui.close();
        }
        ui.separator();
        clean_up_items(ui, s, acts);
    });
    // The same two, small and stacked, as Outlook's ribbon has them.
    widgets::small_stack(ui, |ui| {
        if widgets::small_button(ui, Icon::Ignore, if ignoring { "Stop ignoring" } else { "Ignore" }, t, enabled("mail.ignore"))
            .on_hover_text(tl!("Its messages, and replies that arrive later, go to Deleted Items"))
            .clicked()
        {
            acts.push(Action::Run("mail.ignore", json!({})));
        }
        let can = enabled("mail.cleanUp") || (enabled("folder.cleanUp") && !s.view_read_only());
        let r = widgets::small_button(ui, Icon::Delete, "Clean up", t, can);
        egui::Popup::menu(&r).show(|ui| clean_up_items(ui, s, acts));
    });
    if widgets::big_button(ui, Icon::Archive, "Archive", t, enabled("mail.archive")).on_hover_text(tl!("Archive (Backspace)")).clicked() {
        acts.push(Action::Run("mail.archive", json!({})));
    }
    let in_junk = s.view_role() == Some(FolderRole::Junk);
    let (jid, jl) = if in_junk { ("mail.notJunk", "Not junk") } else { ("mail.junk", "Report junk") };
    if widgets::big_button(ui, Icon::Junk, jl, t, enabled(jid)).clicked() {
        acts.push(Action::Run(jid, json!({})));
    }
    // The Junk drop-down: the sender's lists, as Outlook's.
    let r = widgets::big_more(ui, "Junk options", t);
    egui::Popup::menu(&r).show(|ui| junk_menu(ui, s, acts));
}

/// Clean Up: what a later reply quotes in full goes to Deleted Items, in the conversation
/// selected or in the whole folder.
fn clean_up_items(ui: &mut Ui, s: &Session, acts: &mut Vec<Action>) {
    let tip = tl!("Messages quoted in full by a later reply go to Deleted Items");
    if ui.add_enabled(can_run(s, "mail.cleanUp"), egui::Button::new(tl!("Clean up conversation"))).on_hover_text(tip).clicked() {
        acts.push(Action::Run("mail.cleanUp", json!({})));
        ui.close();
    }
    if ui.add_enabled(can_run(s, "folder.cleanUp") && !s.view_read_only(), egui::Button::new(tl!("Clean up folder"))).on_hover_text(tip).clicked() {
        acts.push(Action::Run("folder.cleanUp", json!({})));
        ui.close();
    }
}

/// Tags: read or unread, the flag and its follow-up, categories, pinned, snoozed, and Exchange's
/// archive and retention policies for the mail selected.
fn tags_group(s: &Session, t: &theme::Tokens, ui: &mut Ui, acts: &mut Vec<Action>) {
    let enabled = |id: &str| can_run(s, id);
    let first = s.first_selected();
    let first_unread = first.is_some_and(|m| !m.flags.seen);
    let (ricon, rlabel) = if first_unread { (Icon::Read, "Mark read") } else { (Icon::Unread, "Mark unread") };
    if widgets::big_button(ui, ricon, rlabel, t, enabled("mail.toggleRead")).on_hover_text("Read / Unread (Ctrl+Q / Ctrl+U)").clicked() {
        acts.push(Action::Run("mail.toggleRead", json!({})));
    }
    if widgets::big_button(ui, Icon::Flag, "Flag", t, enabled("mail.flag") && !s.selection.is_empty())
        .on_hover_text(tl!("Flag / Unflag (Insert)"))
        .clicked()
    {
        acts.push(Action::Run("mail.flag", json!({})));
    }
    // Follow Up: when it's due, as Outlook's flag drop-down.
    let r = widgets::big_more(ui, "Follow up", t);
    egui::Popup::menu(&r).show(|ui| organize::follow_up_menu(ui, s, t, acts, None));
    let sel = !s.selection.is_empty();
    let r = widgets::big_button(ui, Icon::Tag, "Categorize", t, sel);
    egui::Popup::menu(&r).show(|ui| organize::categorize_menu(ui, s, t, acts));
    let pinned = first.is_some_and(|m| m.flags.pinned());
    if widgets::big_button(ui, Icon::Pin, if pinned { "Unpin" } else { "Pin" }, t, sel).clicked() {
        acts.push(Action::Run("mail.pin", json!({"on": !pinned})));
    }
    let r = widgets::big_button(ui, Icon::Clock, "Snooze", t, sel);
    egui::Popup::menu(&r).show(|ui| organize::snooze_menu(ui, s, t, acts));
    // The policies Exchange offers for the mail selected, as its right-click menu has them;
    // there where an account offers some.
    if !s.offers_policies() {
        return;
    }
    let key = first.map(|m| m.key.clone()).filter(|k| s.offers_policy(&k.account, &k.folder));
    let r = widgets::big_button(ui, Icon::Clock, "Policy", t, key.is_some() && (enabled("mail.retentionPolicy") || enabled("mail.archivePolicy")));
    if let Some(k) = &key {
        egui::Popup::menu(&r).show(|ui| crate::panes::policy::policy_parts(ui, s, acts, crate::panes::policy::PolicyFor::Mail(k)));
    }
}

/// Search contacts, as Outlook's Find group has it: the contacts matching what's typed listed
/// under the box; one clicked (or the first, on Enter) opens their card in People.
fn find_contact(s: &Session, st: &mut UiState, ui: &mut Ui, acts: &mut Vec<Action>) {
    let r = ui.add(egui::TextEdit::singleline(&mut st.contact_search).desired_width(150.0).hint_text(tl!("Search people")));
    let query = st.contact_search.trim().to_string();
    let found = if query.is_empty() { Vec::new() } else { contacts_found(ui.ctx(), s, &query) };
    let mut open = |uid: &str, st: &mut UiState| {
        acts.push(Action::OpenPerson { uid: uid.to_string(), cards: false });
        st.contact_search.clear();
    };
    if r.lost_focus()
        && ui.input(|i| i.key_pressed(egui::Key::Enter))
        && let Some((uid, ..)) = found.first()
    {
        open(uid, st);
        return;
    }
    let shown = if query.is_empty() {
        Some(egui::SetOpenCommand::Bool(false))
    } else if r.changed() || r.gained_focus() {
        Some(egui::SetOpenCommand::Bool(true))
    } else {
        None
    };
    let mut picked = None;
    egui::Popup::from_response(&r)
        .id(r.id.with("found"))
        .open_memory(shown)
        .kind(egui::PopupKind::Popup)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(220.0);
            if found.is_empty() {
                ui.label(RichText::new(tl!("No one matches.")).weak());
            }
            for (uid, name, email) in &found {
                let text = if email.is_empty() { name.clone() } else { format!("{name} <{email}>") };
                if ui.button((widgets::menu_icon(Some(Icon::Person)), text)).clicked() {
                    picked = Some(uid.clone());
                    ui.close();
                }
            }
        });
    if let Some(uid) = picked {
        open(&uid, st);
    }
}

/// The contacts matching `query` (their id, name and first address), the first few by name:
/// worked out once per search and per change to the address books, not at every frame (the
/// books can hold thousands).
fn contacts_found(ctx: &egui::Context, s: &Session, query: &str) -> Vec<(String, String, String)> {
    // One search kept, the last: what's typed next replaces it.
    let id = egui::Id::unique("contacts-found");
    if let Some((revision, kept, found)) = ctx.data(|d| d.get_temp::<(u64, String, Vec<(String, String, String)>)>(id))
        && revision == s.pim_revision
        && kept == query
    {
        return found;
    }
    let found: Vec<(String, String, String)> = s
        .people(query)
        .into_iter()
        .take(CONTACTS_LISTED)
        .map(|p| (p.card.uid.clone(), p.card.display(), p.card.emails.first().map(|e| e.value.trim().to_string()).unwrap_or_default()))
        .collect();
    ctx.data_mut(|d| d.insert_temp(id, (s.pim_revision, query.to_string(), found.clone())));
    found
}
