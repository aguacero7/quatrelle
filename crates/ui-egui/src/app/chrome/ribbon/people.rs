// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! People's ribbon: Home, and Folder (the address book shown).

use super::*;

/// Home: a new contact, the one picked changed or deleted, and how they're listed.
pub(super) fn home(s: &Session, st: &mut UiState, ui: &mut Ui, groups: &mut widgets::Groups, acts: &mut Vec<Action>) {
    let t = st.tokens;
    if widgets::big_accent(ui, Icon::Person, "New contact", &t, !s.accounts.is_empty()).clicked() {
        acts.push(Action::Dialog(Dialog::new_contact()));
    }
    groups.end(ui, &t, "New");
    let picked = st.person.as_deref().and_then(|u| s.find_person(u));
    // Someone in a shared (read-only) address book can't be changed here.
    let picked = picked.filter(|p| !s.person_read_only(&p.card.uid));
    if widgets::big_button(ui, Icon::Drafts, "Edit", &t, picked.is_some()).clicked()
        && let Some(p) = &picked
    {
        acts.push(Action::Dialog(Dialog::edit_contact(&p.card)));
    }
    if widgets::big_button(ui, Icon::Delete, "Delete", &t, picked.is_some()).clicked()
        && let Some(p) = &picked
    {
        acts.push(Action::Dialog(Dialog::ConfirmDeleteContact { uid: p.card.uid.clone(), name: p.card.display() }));
    }
    // Outlook's Change View: the list with a card, business cards, a phone list.
    groups.end(ui, &t, "Actions");
    for v in crate::people::PeopleView::ALL {
        if widgets::big_toggle(ui, v.icon(), v.label(), &t, st.people_view == v).clicked() {
            st.people_view = v;
        }
    }
    // The list's columns (also from its header's right-click).
    if st.people_view == crate::people::PeopleView::Phone {
        let r = widgets::big_button(ui, Icon::Layout, "Columns", &t, true);
        egui::Popup::menu(&r)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| crate::people::column_menu(ui, &mut st.people_list));
    }
    groups.last(ui, &t, "Current view");
}

/// Folder: the address book shown, as a click in the side pane chooses it (every one, or one
/// alone), when there's more than one.
pub(super) fn folder(s: &Session, st: &mut UiState, ui: &mut Ui, groups: &mut widgets::Groups) {
    let t = st.tokens;
    let all = crate::people::all_books(s);
    let accounts = all.iter().map(|(a, _, _)| a).collect::<std::collections::BTreeSet<_>>().len();
    let r = widgets::big_button(ui, Icon::AddressBook, "Address book", &t, all.len() > 1);
    egui::Popup::menu(&r).show(|ui| {
        if ui.radio(st.people_book.is_none(), tl!("All contacts")).clicked() {
            st.people_book = None;
            ui.close();
        }
        for (account, b, email) in &all {
            let on = st.people_book.as_ref().is_some_and(|(a, x)| a == account && *x == b.id);
            if ui.radio(on, crate::people::book_label(b, email, accounts)).clicked() {
                st.people_book = Some((account.clone(), b.id.clone()));
                ui.close();
            }
        }
    });
    groups.last(ui, &t, "Address books");
}
