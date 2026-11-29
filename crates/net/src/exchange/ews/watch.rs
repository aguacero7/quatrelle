// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! EWS: the rule watch's other signals — the automatic replies, the delegates, the Inbox's
//! permissions, hidden folders, and (behind a flag) the Inbox's associated `IPM.Rule.*` items
//! (rules an editor like MFCMAPI can leave hidden from `GetInboxRules`). Each signal is read on
//! its own, so one refused operation doesn't hide the others, and every count is capped.

use super::*;
use quatrelle_model::organize::rulewatch::signals::{Maybe, OofSignal, Signals};

/// FNV-1a: stable across builds, and the account document's schema versions it anyway.
fn fnv(text: &str) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in text.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

mod ops;
pub(crate) mod rules;

impl Client {
    /// All the watch's signals in one pass.
    pub fn watch_signals(&self, associated_rules: bool) -> Signals {
        Signals {
            oof: match self.vacation() {
                Ok(v) => Maybe::ok(OofSignal {
                    enabled: v.enabled,
                    // `outside` empty is Exchange's "All": every outside sender gets a reply.
                    outside_all: v.outside.is_empty(),
                    external_reply: v.external.is_some(),
                    text_hash: fnv(&format!("{}\u{1}{}", v.text, v.external.unwrap_or_default())),
                }),
                Err(e) => Maybe::err(e.to_string()),
            },
            delegates: match self.delegate_list() {
                Ok(list) => Maybe::ok(list),
                Err(e) => Maybe::err(e.to_string()),
            },
            permissions: match self.inbox_permissions() {
                Ok(list) => Maybe::ok(list),
                Err(e) => Maybe::err(e.to_string()),
            },
            hidden_folders: match self.hidden_folders() {
                Ok(list) => Maybe::ok(list),
                Err(e) => Maybe::err(e.to_string()),
            },
            associated_rules: if associated_rules {
                match self.associated_rule_items() {
                    Ok(list) => Maybe::ok(list),
                    Err(e) => Maybe::err(e.to_string()),
                }
            } else {
                Maybe::default() // not asked: no value, no error
            },
        }
    }
}
