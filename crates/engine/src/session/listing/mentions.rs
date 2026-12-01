// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! The session: a message whose source came is marked when it mentions the account's own
//! address (`@…` as a `mailto:` link in its HTML), so the list shows an `@` for it and the
//! Mentioned filter keeps it. Worked out once per message, bounded, and kept with the folder
//! on disk.

use std::collections::HashSet;
use std::sync::Arc;

use super::*;

impl Session {
    /// The account's own addresses, lowercased: its email, its login when that is an address,
    /// the address its OAuth provider signed in as, and the ones mail was sent from through it.
    pub fn own_addresses_of(&self, account: &str) -> Vec<String> {
        let Some(a) = self.account(account) else { return Vec::new() };
        let c = &a.config;
        let mut v: Vec<String> = Vec::new();
        let mut push = |x: &str| {
            let x = x.trim().to_lowercase();
            if x.contains('@') && !x.chars().any(char::is_whitespace) && !v.contains(&x) {
                v.push(x);
            }
        };
        push(&c.email);
        push(&c.username);
        if let Some(u) = &c.oauth_user {
            push(u);
        }
        for s in &c.send_from {
            push(s);
        }
        v
    }

    /// A message's source came ([`Event::Body`]): when its HTML mentions the account's own
    /// address outside what it quotes ([`mime::rich::mention::mentions_own`]), the message is
    /// marked so in its folder's list, once (the mark is kept with the folder on disk), and the
    /// list's entry takes it. A folder whose list isn't in memory (let go to keep the cache
    /// small, or never read) is read from the disk for it: its source is read only once, so a
    /// mark not made now never would be. Mail whose source came before isn't read again.
    pub(crate) fn mentioned_arrived(&mut self, key: &MessageKey, raw: &[u8]) {
        let own = self.own_addresses_of(&key.account);
        if own.is_empty() {
            return;
        }
        let Some(html) = mime::html_body(raw) else { return };
        if !mime::rich::mention::mentions_own(&html, &own) {
            return;
        }
        self.mark_mentioned(key);
    }

    /// A message that mentions the account ([`Session::mentioned_arrived`], or read with what
    /// the cache got: [`Session::read_arrivals_here`]) marked so in its folder's list, once, and
    /// kept on disk; the list's entry takes it.
    pub(crate) fn mark_mentioned(&mut self, key: &MessageKey) {
        let store = self.store.clone();
        if let Err(e) = self.load_cached(&key.account, &key.folder) {
            log::warn!("a mention's folder couldn't be read: {e}");
        }
        let k = (key.account.clone(), key.folder.clone());
        let Some(st) = self.cache.get_mut(&k).filter(|st| st.validity == key.validity) else { return };
        let Some(slot) = st.messages.iter_mut().find(|m| m.key.uid == key.uid) else { return };
        if slot.mentioned {
            return;
        }
        Arc::make_mut(slot).mentioned = true;
        let now = slot.clone();
        let mut changed = HashSet::new();
        changed.insert(key.uid);
        if let Some(store) = &store
            && let Err(e) = store.save_folder_changed(&key.account, &key.folder, st, &changed)
        {
            log::warn!("a mention mark couldn't be kept on disk: {e}");
        }
        match self.index_of(key) {
            Some(i) => {
                if let Some(entry) = self.list.get_mut(i) {
                    *entry = now;
                }
                self.revision = self.revision.wrapping_add(1);
            }
            // Not in the list as it stands: it was left out by the Mentioned filter — the list
            // is built again; any other filter leaves it out as before.
            None if self.search.is_none() && self.view != View::Outbox && self.filter == ListFilter::Mentioned => {
                self.refresh_list();
            }
            None => {}
        }
    }
}
