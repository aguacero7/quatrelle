// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! The store: the message sources written since the window last took them. Whatever brings one
//! — a sync downloading ahead (IMAP, JMAP, Graph, Exchange's Cached Exchange Mode), a message
//! opened and downloaded, POP — writes it through [`Store::write_body`], and most tell the window
//! only that the folder changed: what reads every new message (the fraud watch) takes them here,
//! each once. Many written together ([`Store::write_bodies`]: an import) aren't new mail and
//! aren't noted.

use std::collections::VecDeque;

use crate::*;

/// The most sources noted and not taken: past it, the oldest are let go (counted).
pub const ARRIVALS_MAX: usize = 4096;

/// The sources noted, oldest first, and how many were let go since they were last taken.
#[derive(Debug, Default)]
pub(crate) struct Arrivals {
    keys: VecDeque<MessageKey>,
    dropped: u64,
}

impl Store {
    /// A source was written: noted for [`Store::take_arrivals`].
    pub(super) fn note_arrival(&self, key: &MessageKey) {
        let mut a = self.arrivals.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if a.keys.len() >= ARRIVALS_MAX {
            a.keys.pop_front();
            a.dropped = a.dropped.saturating_add(1);
        }
        a.keys.push_back(key.clone());
    }

    /// The sources written since this was last asked (clones of the store share them), oldest
    /// first, each once; and how many were let go meanwhile, past [`ARRIVALS_MAX`].
    pub fn take_arrivals(&self) -> (Vec<MessageKey>, u64) {
        let mut a = self.arrivals.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if a.keys.is_empty() && a.dropped == 0 {
            return (Vec::new(), 0);
        }
        let mut seen: HashSet<MessageKey> = HashSet::new();
        let keys = std::mem::take(&mut a.keys).into_iter().filter(|k| seen.insert(k.clone())).collect();
        (keys, std::mem::take(&mut a.dropped))
    }
}
