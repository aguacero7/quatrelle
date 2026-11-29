// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! The contacts flagged to follow up on this computer (their servers keep nowhere for a flag),
//! read from the preferences as a file from outside is: bounded, the odd entry left out.

use std::collections::BTreeMap;

use quatrelle_model::vcard::ContactFlag;

/// The longest key kept (an account's id and a contact's uid).
const KEY_MAX: usize = 1024;

/// The flags as saved, at most [`crate::session::pim::MAX_CONTACT_FLAGS`], each with a short key
/// and a due day that's a day (or none).
/// Each entry on its own: one that isn't a flag goes, not the others with it.
pub(super) fn checked_contact_flags<'de, D: serde::Deserializer<'de>>(d: D) -> Result<BTreeMap<String, ContactFlag>, D::Error> {
    let read = <BTreeMap<String, serde_json::Value> as serde::Deserialize>::deserialize(d)?;
    Ok(read
        .into_iter()
        .filter_map(|(k, v)| Some((k, serde_json::from_value::<ContactFlag>(v).ok()?)))
        .filter(|(k, f)| !k.is_empty() && k.len() <= KEY_MAX && (f.due.is_empty() || quatrelle_model::job::is_day(&f.due)))
        .take(crate::session::pim::MAX_CONTACT_FLAGS)
        .collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_settings_file_says_only_so_much() {
        let mut many = serde_json::Map::new();
        for i in 0..3000 {
            many.insert(format!("a\u{1f}u{i}"), serde_json::json!({"due": "2026-12-01"}));
        }
        many.insert("a\u{1f}odd".into(), serde_json::json!({"due": "tomorrow"}));
        many.insert("k".repeat(5000), serde_json::json!({}));
        let prefs: crate::Prefs = serde_json::from_value(serde_json::json!({"contactFlags": many})).unwrap_or_default();
        assert_eq!(prefs.contact_flags.len(), crate::session::pim::MAX_CONTACT_FLAGS);
        assert!(prefs.contact_flags.values().all(|f| f.due == "2026-12-01"));
        // One entry that isn't a flag leaves the others.
        let odd = serde_json::json!({"contactFlags": {"a\u{1f}u1": {"due": "2026-12-01"}, "a\u{1f}u2": 5, "a\u{1f}u3": {"done": true}}});
        let prefs: crate::Prefs = serde_json::from_value(odd).unwrap_or_default();
        assert_eq!(prefs.contact_flags.keys().map(String::as_str).collect::<Vec<_>>(), ["a\u{1f}u1", "a\u{1f}u3"]);
    }
}
