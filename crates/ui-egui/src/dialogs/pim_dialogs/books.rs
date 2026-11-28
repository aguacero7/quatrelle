// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! People's Folder tab: a new address book's name, another name for one, whether to delete one
//! with its contacts (always asked), and what an address book is.

use quatrelle_engine::model::pim::{BOOK_NAME_CHARS, BookInfo, plain_name};

use super::*;
use crate::dialogs::{buttons, close_row, title};

/// What's asked of an address book.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BookAsk {
    New,
    Rename { book: String },
    Delete { book: String, contacts: usize },
}

/// An address book made, renamed or deleted: the account, what's asked, the name typed (the
/// book's own when it's deleted) and what the engine said against it.
#[derive(Clone, Debug)]
pub struct BookForm {
    pub account: String,
    pub ask: BookAsk,
    pub name: String,
    pub error: Option<String>,
}

impl BookForm {
    /// A question to answer before going on (read as an alert).
    pub fn deleting(&self) -> bool {
        matches!(self.ask, BookAsk::Delete { .. })
    }
}

impl Dialog {
    pub fn new_book(account: &str) -> Dialog {
        Dialog::BookChange(Box::new(BookForm { account: account.to_string(), ask: BookAsk::New, name: String::new(), error: None }))
    }

    /// Rename `b`, its name made plain to start from.
    pub fn rename_book(account: &str, b: &BookInfo) -> Dialog {
        let name: String = plain_name(&b.name).chars().take(BOOK_NAME_CHARS).collect();
        let ask = BookAsk::Rename { book: b.id.clone() };
        Dialog::BookChange(Box::new(BookForm { account: account.to_string(), ask, name, error: None }))
    }

    /// Whether to delete `b` and the contacts this computer has of it.
    pub fn delete_book(s: &Session, account: &str, b: &BookInfo) -> Dialog {
        let contacts = s.pim.get(account).map_or(0, |p| p.cards.iter().filter(|c| c.book == b.id).count());
        let ask = BookAsk::Delete { book: b.id.clone(), contacts };
        Dialog::BookChange(Box::new(BookForm { account: account.to_string(), ask, name: plain_name(&b.name), error: None }))
    }
}

/// New address book or Rename address book (its name, one line), or Delete address book (a
/// question that says what goes with it).
pub(crate) fn draw_book_change(ui: &mut Ui, f: &mut BookForm, s: &Session, t: &Tokens, acts: &mut Vec<Action>) -> bool {
    if let BookAsk::Delete { book, contacts } = &f.ask {
        ui.set_width(400.0);
        title(ui, t, "Delete address book");
        let text = tf!("Delete the address book {name} and the {count} contacts in it?", name = f.name, count = contacts);
        ui.add(egui::Label::new(RichText::new(text).color(t.dim)).wrap());
        let after = if s.book_server(&f.account) == Some(quatrelle_engine::BookServer::Exchange) {
            tl!("On Exchange they go to Deleted Items.")
        } else {
            tl!("They can't be brought back from Quatrelle.")
        };
        ui.add(egui::Label::new(RichText::new(after).color(t.dim).small()).wrap());
        if let Some(e) = &f.error {
            ui.label(RichText::new(e.as_str()).color(t.danger).small());
        }
        let (ok, cancel) = buttons(ui, t, "Delete", true);
        if ok {
            f.error = None;
            acts.push(Action::Submit("book.delete", json!({"account": f.account, "book": book})));
        }
        return !cancel;
    }
    let renaming = matches!(f.ask, BookAsk::Rename { .. });
    ui.set_width(360.0);
    title(ui, t, if renaming { "Rename address book" } else { "New address book" });
    if !renaming {
        let who = s.account(&f.account).map(|a| a.config.email.clone()).unwrap_or_default();
        ui.label(RichText::new(tf!("Made in {account}", account = who)).color(t.dim).small());
        if s.book_server(&f.account) != Some(quatrelle_engine::BookServer::Here) {
            ui.label(RichText::new(tl!("It shows once the server has made it, at the next sync.")).color(t.faint).small());
        }
        ui.add_space(4.0);
    }
    let edit = egui::TextEdit::singleline(&mut f.name).hint_text(tl!("Address book name")).char_limit(BOOK_NAME_CHARS).desired_width(f32::INFINITY);
    let r = ui.add(edit);
    if ui.memory(|m| m.focused().is_none()) {
        r.request_focus();
    }
    // One field: Enter means OK wherever the focus is.
    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
    if let Some(e) = &f.error {
        ui.label(RichText::new(e.as_str()).color(t.danger).small());
    }
    let ready = !f.name.trim().is_empty();
    let (ok, cancel) = buttons(ui, t, if renaming { "Rename" } else { "Create" }, ready);
    if (ok || enter) && ready {
        f.error = None;
        let name = f.name.trim();
        match &f.ask {
            BookAsk::Rename { book } => acts.push(Action::Submit("book.rename", json!({"account": f.account, "book": book, "name": name}))),
            _ => acts.push(Action::Submit("book.create", json!({"account": f.account, "name": name}))),
        }
    }
    !cancel
}

/// What an address book is: its account, where it's kept, how many contacts this computer has
/// of it, and whether it can be changed here (and why not).
pub(crate) fn draw_book_properties(ui: &mut Ui, account: &str, book: &str, s: &Session, t: &Tokens) -> bool {
    ui.set_width(420.0);
    let Ok(p) = s.book_properties(account, book) else {
        title(ui, t, "Address book properties");
        ui.label(RichText::new(tl!("This address book is no longer listed.")).color(t.dim));
        return close_row(ui);
    };
    let name = p["name"].as_str().map(plain_name).unwrap_or_default();
    let name = if book == quatrelle_engine::model::pim::LOCAL || name.is_empty() { tl!("Contacts").to_string() } else { name };
    title(ui, t, &tf!("{folder} Properties", folder = name));
    let kept = match p["kept"].as_str() {
        Some("carddav") => tl!("On the account's CardDAV server"),
        Some("exchange") => tl!("On the Exchange server"),
        Some("microsoft365") => tl!("On Microsoft 365"),
        _ => tl!("Kept on this computer"),
    };
    let whose = if p["shared"].as_bool() == Some(true) {
        tl!("Shared with you: read-only")
    } else if p["main"].as_bool() == Some(true) {
        tl!("Your own: new contacts go here")
    } else {
        tl!("Your own")
    };
    let rows = [
        (tl!("Account"), p["email"].as_str().unwrap_or_default().to_string()),
        (tl!("Where"), kept.to_string()),
        (tl!("Whose"), whose.to_string()),
        (tl!("Contacts on this computer"), p["contacts"].as_u64().unwrap_or(0).to_string()),
    ];
    egui::Grid::new("book-props").num_columns(2).spacing(vec2(16.0, 6.0)).show(ui, |ui| {
        for (label, value) in rows {
            ui.label(RichText::new(label).color(t.dim));
            ui.label(value);
            ui.end_row();
        }
    });
    if let Some(why) = p["whyNot"].as_str() {
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(tf!("Not renamed or deleted here: {why}", why = tl!(why))).color(t.faint).small()).wrap());
    }
    ui.add_space(8.0);
    close_row(ui)
}
