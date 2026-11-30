// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! EWS: the rule watch's other signals — the automatic replies, the delegates, the Inbox's
//! permissions, hidden folders, and (behind a flag) the Inbox's associated `IPM.Rule.*` items
//! (rules an editor like MFCMAPI can leave hidden from `GetInboxRules`). Each signal is read on
//! its own, so one refused operation doesn't hide the others, and every count is capped.

use super::*;
use quatrelle_model::organize::rulewatch::signals::{Maybe, OofSignal, Signals};

mod ops;
pub(crate) mod rules;
pub use ops::{MAX_ASSOC, MAX_DELEGATES, MAX_HIDDEN, MAX_NAME, MAX_PERMS, Page, associated_listed, delegates_listed, hidden_listed, readers_of};

impl Client {
    /// All the watch's signals in one pass.
    pub fn watch_signals(&self, associated_rules: bool) -> Signals {
        Signals {
            oof: match self.vacation() {
                Ok(v) => Maybe::ok(OofSignal::of(&v)),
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
