// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! People's Folder tab: an address book made in an account, one of the account's own renamed or
//! deleted (always asked first) where Quatrelle can, the book shown chosen, and a book's
//! properties. Each greyed, with why, where it can't be done.

use quatrelle_engine::model::pim::BookInfo;

use super::*;

/// Folder: New, Actions (rename, delete), Address books (the one shown), Properties.
pub(crate) fn folder(s: &Session, st: &mut UiState, ui: &mut Ui, groups: &mut widgets::Groups, acts: &mut Vec<Action>) {
    let t = st.tokens;
    let accounts: Vec<&quatrelle_engine::AccountState> = s.accounts.iter().collect();
    let makes: Vec<&quatrelle_engine::AccountState> = accounts.iter().copied().filter(|a| s.book_change(&a.config.id, None).is_ok()).collect();
    let r = widgets::big_button(ui, Icon::AddressBook, "New address book", &t, !makes.is_empty());
    let r = match accounts.first().and_then(|a| s.book_change(&a.config.id, None).err()) {
        Some(why) if makes.is_empty() => r.on_disabled_hover_text(tl!(why.reason())),
        _ => r,
    };
    match makes.as_slice() {
        [one] => {
            if r.clicked() {
                acts.push(Action::Dialog(Dialog::new_book(&one.config.id)));
            }
        }
        several => {
            egui::Popup::menu(&r).show(|ui| {
                for a in several {
                    if ui.button(a.config.email.as_str()).clicked() {
                        acts.push(Action::Dialog(Dialog::new_book(&a.config.id)));
                        ui.close();
                    }
                }
            });
        }
    }
    groups.end(ui, &t, "New");
    let all = crate::people::all_books(s);
    let own: Vec<&(String, BookInfo, String)> = all.iter().filter(|(a, b, _)| s.book_change(a, Some(&b.id)).is_ok()).collect();
    let why = tl!("Only the address books you made, not the one new contacts go to nor one shared with you");
    book_menu(s, &t, ui, Icon::Rename, "Rename address book", &own, why, acts, |_, a, b| Dialog::rename_book(a, b));
    book_menu(s, &t, ui, Icon::Delete, "Delete address book", &own, why, acts, Dialog::delete_book);
    groups.end(ui, &t, "Actions");
    shown_book(s, st, ui);
    groups.end(ui, &t, "Address books");
    let (items, why) = permission_books(s);
    widgets::small_stack(ui, |ui| {
        sharing::button(ui, &t, Icon::People, "Share contacts", &items, why, true, true, acts);
        open_shared_contacts(s, &t, ui, true, acts);
        sharing::button(ui, &t, Icon::Lock, "Address book permissions", &items, why, false, true, acts);
    });
    groups.end(ui, &t, "Share");
    let every: Vec<&(String, BookInfo, String)> = all.iter().collect();
    book_menu(s, &t, ui, Icon::Info, "Address book properties", &every, "", acts, |_, a, b| Dialog::BookProperties {
        account: a.to_string(),
        book: b.id.clone(),
    });
    groups.last(ui, &t, "Properties");
}

/// A large button whose menu lists `books` by name, a click opening `dialog` for the one picked;
/// greyed when there's none (`why` then said).
#[allow(clippy::too_many_arguments)]
fn book_menu(
    s: &Session,
    t: &theme::Tokens,
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    books: &[&(String, BookInfo, String)],
    why: &str,
    acts: &mut Vec<Action>,
    dialog: impl Fn(&Session, &str, &BookInfo) -> Dialog,
) {
    let accounts = crate::people::all_books(s).iter().map(|(a, _, _)| a.clone()).collect::<std::collections::BTreeSet<_>>().len();
    let r = widgets::big_button(ui, icon, label, t, !books.is_empty());
    let r = if books.is_empty() && !why.is_empty() { r.on_disabled_hover_text(why) } else { r };
    egui::Popup::menu(&r).show(|ui| {
        egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
            for (account, b, email) in books {
                if ui.button(crate::people::book_label(b, email, accounts)).clicked() {
                    acts.push(Action::Dialog(dialog(s, account, b)));
                    ui.close();
                }
            }
        });
    });
}

/// The address book shown, as a click in the side pane chooses it (every one, or one alone),
/// when there's more than one.
fn shown_book(s: &Session, st: &mut UiState, ui: &mut Ui) {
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
}
