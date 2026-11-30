// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! People: the contact groups kept in an account's own Exchange address books (Outlook's
//! personal groups). A server that doesn't resolve one by its name (grommunio's `ResolveNames`
//! finds none) still has it here: it's offered by name in a message's fields, its suggestions
//! and the address book, by its item id (`Team <group:ID>`), and expanded into its members when
//! the message goes, as Outlook expands a personal group ([`Session::people_expand`]).

use quatrelle_model::addr::valid_item_id;
use quatrelle_model::search::fold_word;
use quatrelle_model::{Addressee, AddresseeKind};

use super::*;

/// Most groups offered for one name.
const MAX_FITTING: usize = 20;
/// Most groups looked at in an account (an address book of a few thousand has a few dozen).
const MAX_GROUPS: usize = 2000;

/// A contact group kept here: whose, in which book, its card, and itself as a field's entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptGroup {
    pub account: String,
    pub book: String,
    pub uid: String,
    pub who: Addressee,
}

impl Session {
    /// The contact groups kept in `account`'s own Exchange address books (every account's when
    /// `None`), each with its item id: a field can take one and expand it.
    pub fn kept_groups(&self, account: Option<&str>) -> Vec<KeptGroup> {
        let mut out = Vec::new();
        for (a, p) in self.pim.iter().filter(|(a, _)| account.is_none_or(|x| x == a.as_str())) {
            if self.book_server(a) != Some(BookServer::Exchange) {
                continue;
            }
            for c in &p.cards {
                if out.len() >= MAX_GROUPS {
                    return out;
                }
                out.extend(group_of(a, c));
            }
        }
        out
    }

    /// The contact group a card is, when it's one kept in an Exchange address book.
    pub fn kept_group(&self, uid: &str) -> Option<KeptGroup> {
        let (a, c) = self.pim.iter().find_map(|(a, p)| p.cards.iter().find(|c| c.card.uid == uid).map(|c| (a, c)))?;
        if self.book_server(a) != Some(BookServer::Exchange) {
            return None;
        }
        group_of(a, c)
    }

    /// `account`'s contact groups a name fits: by its whole name, or the start of a word of it
    /// (case and accents aside, as the names here are matched).
    pub(crate) fn groups_named(&self, account: &str, token: &str) -> Vec<Addressee> {
        let typed = fold_word(token.trim());
        if typed.is_empty() {
            return Vec::new();
        }
        self.kept_groups(Some(account))
            .into_iter()
            .filter(|g| {
                let name = fold_word(&g.who.name);
                name.contains(typed.as_ref())
            })
            .take(MAX_FITTING)
            .map(|g| g.who)
            .collect()
    }
}

impl Session {
    /// The contact groups whose name has `query` in it (every one for none), each as the address
    /// book lists it: its name, and its reference where an address would be (`group:ID`), which a
    /// field takes as the group. Only `book`'s (`(account, book)`) when given.
    pub(crate) fn groups_listed(&self, book: Option<(&str, &str)>, query: &str) -> Vec<EmailAddress> {
        let typed = fold_word(query.trim());
        self.kept_groups(book.map(|(a, _)| a))
            .into_iter()
            .filter(|g| book.is_none_or(|(_, b)| g.book == b))
            .filter(|g| typed.is_empty() || fold_word(&g.who.name).contains(typed.as_ref()))
            .map(|g| EmailAddress::new(g.who.name, quatrelle_model::addr::group_ref(&g.who.item_id)))
            .collect()
    }
}

/// A card of `account`'s as a contact group kept here: one of a book on the server, with a
/// usable item id.
fn group_of(account: &str, c: &quatrelle_model::pim::StoredCard) -> Option<KeptGroup> {
    if quatrelle_model::pim::is_local_book(&c.book) || !c.card.is_group() {
        return None;
    }
    let id = c.href.strip_prefix("contact:").filter(|id| valid_item_id(id))?;
    let who = Addressee { item_id: id.to_string(), ..Addressee::new(c.card.display(), "", AddresseeKind::ContactGroup) };
    Some(KeptGroup { account: account.to_string(), book: c.book.clone(), uid: c.card.uid.clone(), who })
}
