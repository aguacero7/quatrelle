// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! EWS: what a session learns of a server that answers otherwise than Exchange documents (a
//! grommunio server, among others), so the next request is asked the way it's answered. Seen
//! once, it holds until the session ends: a server doesn't change its ways under a session.

use super::*;

/// What this session learnt of the server.
#[derive(Clone, Debug, Default)]
pub(crate) struct Learnt {
    /// Whether the server searches by the words of a `QueryString` (Exchange's own index): `None`
    /// until a search tells, `Some(false)` for one that ignores them and lists every message of
    /// the folders asked.
    words: Cell<Option<bool>>,
    /// A search by fields leaves the recipients out: the server refused them.
    narrow_search: Cell<bool>,
}

impl Learnt {
    pub(crate) fn narrow_search(&self) -> bool {
        self.narrow_search.get()
    }

    pub(crate) fn note_narrow_search(&self) {
        self.narrow_search.set(true);
    }
}

impl Client {
    /// Whether the server searches by words, as far as this session knows.
    pub(crate) fn words_searched(&self) -> Option<bool> {
        self.learnt.words.get()
    }

    /// What a search told of the server's searching by words, said once in the log.
    pub(crate) fn note_words_heeded(&self, heeded: bool) {
        if self.learnt.words.replace(Some(heeded)).is_none() && !heeded {
            log::info!("ews: the server lists every message for a search by words: searched by the subject and the addresses this session");
        }
    }
}
