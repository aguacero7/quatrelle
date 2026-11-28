// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! A contact moved to another address book, and one forwarded as a vCard on a new message.
//!
//! A move within an account deletes the contact from its book on the server and makes it in the
//! other one at the next sync (deletions go first, the contact staying here until it's made);
//! to another account it's made there under a uid of its own and deleted from the first. Never
//! out of a book shared with the user (it can't be deleted there).
//!
//! Forwarded, the card goes as a file on a new message the user then addresses and sends:
//! nothing is sent on its own, and what Quatrelle keeps beside the card (a flag kept on this
//! computer, the files a `.pst` import kept with it) stays out.

use quatrelle_model::pim::{HeldKind, is_local_book, plain_name};
use quatrelle_model::vcard;

use super::*;

/// The longest subject given to a forwarded card's message, in characters.
const SUBJECT_MAX: usize = 255;

/// The longest name of a forwarded card's file, in characters (before `.vcf`).
const FILE_NAME_CHARS: usize = 60;

/// A file name for `name`'s card: its letters, digits, spaces and a few signs, never a path.
fn card_file_name(name: &str) -> String {
    let safe: String =
        name.chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '\'') { c } else { ' ' }).take(FILE_NAME_CHARS).collect();
    // Words of dots alone (`..`) go: never a way up.
    let safe = safe.split_whitespace().filter(|w| !w.chars().all(|c| c == '.')).collect::<Vec<_>>().join(" ");
    let safe = safe.trim_matches('.').trim();
    format!("{}.vcf", if safe.is_empty() { "contact" } else { safe })
}

impl Session {
    /// Why a contact can't be moved to `book` of `account` (`None`: it can).
    pub fn contact_move_refused(&self, uid: &str, account: &str, book: &str) -> Option<&'static str> {
        let Some(p) = self.find_person(uid) else { return Some("no such contact") };
        if self.person_read_only(uid) {
            return Some("a contact in an address book shared with you can't be moved from it");
        }
        if p.account == account && p.book == book {
            return Some("the contact is in that address book already");
        }
        let target = self.pim.get(account).and_then(|x| x.books.iter().find(|b| b.id == book));
        match target {
            None => Some("no such address book"),
            Some(b) if b.read_only => Some("an address book shared with you can't be changed here"),
            Some(_) => None,
        }
    }

    /// Move a contact to `book` of `account` (its own account when none).
    pub fn move_contact(&mut self, uid: &str, account: Option<&str>, book: &str) -> CmdResult {
        let from = self.find_person(uid).ok_or_else(|| CmdError::Params(format!("no contact `{uid}`")))?;
        let account = match account {
            Some(a) => self.pim_account(Some(a))?,
            None => from.account.clone(),
        };
        if let Some(why) = self.contact_move_refused(uid, &account, book) {
            return Err(CmdError::Disabled(why.into()));
        }
        let flag = self.contact_flag(uid);
        let src = self.pim_mut(&from.account);
        let stored: Vec<StoredCard> = src.cards.iter().filter(|c| c.card.uid == uid).cloned().collect();
        let Some(first) = stored.first().cloned() else { return Err(CmdError::Params(format!("no contact `{uid}`"))) };
        // Out of where it was: deleted there at the next sync, or held until a sync that may be
        // making it says where.
        let mut src_remote = false;
        for c in &stored {
            if !c.href.is_empty() {
                src_remote = true;
                src.deleted.push(Tombstone { href: c.href.clone(), etag: c.etag.clone(), ..Default::default() });
            } else if !is_local_book(&c.book) && from.account != account {
                deleting::hold_other(&mut src.held, HeldKind::Card, uid);
            }
        }
        src.cards.retain(|c| c.card.uid != uid);
        // Into the other book: made there at the next sync (a uid of its own in another account,
        // where it mustn't meet the one it came from).
        let new_uid = if from.account == account { uid.to_string() } else { self.new_uid() };
        let mut card = first.card.clone();
        card.uid.clone_from(&new_uid);
        let remote = !is_local_book(book);
        let dst_on_card = self.book_server(&account) == Some(BookServer::Exchange) && remote;
        card.flag = if dst_on_card { flag.clone() } else { None };
        let dst = self.pim_mut(&account);
        dst.cards.push(StoredCard { book: book.to_string(), href: String::new(), etag: String::new(), card, dirty: remote });
        if dst_on_card {
            self.prefs.contact_flags.remove(&super::marks::flag_key(&from.account, uid));
        } else if let Some(f) = flag {
            self.prefs.contact_flags.remove(&super::marks::flag_key(&from.account, uid));
            self.prefs.contact_flags.insert(super::marks::flag_key(&account, &new_uid), f);
        }
        if from.account != account {
            self.after_pim_change(&from.account, src_remote);
        }
        self.after_pim_change(&account, remote || src_remote);
        Ok(serde_json::json!({"uid": new_uid, "account": account, "book": book}))
    }

    /// A contact's card as a vCard file on a new message (from the contact's account when it
    /// sends mail, else the one on screen), named after them: left for the user to address and
    /// send. Where messages aren't written in a window of their own, Mail shows it.
    pub fn forward_contact(&mut self, uid: &str, account: Option<&str>) -> CmdResult {
        let p = self.find_person(uid).ok_or_else(|| CmdError::Params(format!("no contact `{uid}`")))?;
        let mut card = p.card.clone();
        // Quatrelle's own, not the person's: their flag on Exchange's item.
        card.flag = None;
        let data = vcard::write(&card).into_bytes();
        let name = card_file_name(&card.display());
        let from = account.map(str::to_string).or_else(|| self.account(&p.account).filter(|a| !a.is_local()).map(|_| p.account.clone()));
        let c = self.new_compose(from.as_deref())?;
        c.subject = plain_name(&card.display()).chars().take(SUBJECT_MAX).collect();
        c.attachments.push(quatrelle_mime::OutAttachment { name: name.clone(), mime: "text/vcard".into(), data, ..Default::default() });
        let (id, window) = (c.id, c.window);
        if !window {
            self.module = Module::Mail;
        }
        Ok(serde_json::json!({"compose": id, "attached": name}))
    }
}

#[cfg(test)]
mod tests {
    use super::card_file_name;

    #[test]
    fn a_cards_file_is_never_a_path() {
        assert_eq!(card_file_name("Ana Lima"), "Ana Lima.vcf");
        assert_eq!(card_file_name("../../etc/passwd"), "etc passwd.vcf");
        assert_eq!(card_file_name("..."), "contact.vcf");
        assert_eq!(card_file_name("a\\b:c*d?\"e<f>|\u{202E}g"), "a b c d e f g.vcf");
        assert_eq!(card_file_name(&"é".repeat(500)).chars().count(), FILE_NAME_CHARS_FOR_TEST + 4);
    }

    const FILE_NAME_CHARS_FOR_TEST: usize = super::FILE_NAME_CHARS;
}
