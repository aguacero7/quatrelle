// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! The reading pane: a mention of the reader (`@…` linked to one of the account's addresses) is
//! lit as Outlook lights it, in bold on the selection's colour; a mention of someone else stays
//! an ordinary link.

use super::*;

impl Body<'_> {
    /// `line` with the reader's mentions in it lit; `None` when it has none (the line is drawn
    /// as it is).
    pub(super) fn with_my_mentions(&self, t: &crate::theme::Tokens, line: &[mime::Span]) -> Option<Vec<mime::Span>> {
        // Looked at once a span starts with `@` in a link: the account's addresses aren't read
        // for every line.
        if !line.iter().any(|sp| sp.link.is_some() && sp.text.trim_start().starts_with('@')) {
            return None;
        }
        let own = self.s.own_addresses_of(&self.key.account);
        if !line.iter().any(|sp| sp.link.as_deref().is_some_and(|l| mime::rich::mention::is_mention_of(&sp.text, l, &own))) {
            return None;
        }
        let rgb = |c: egui::Color32| [c.r(), c.g(), c.b()];
        let mut lit: Option<&str> = None;
        let out = line
            .iter()
            .map(|sp| {
                let link = sp.link.as_deref();
                // The rest of a mention cut into spans (a part in bold) is the same link's.
                let mine = link.is_some_and(|l| mime::rich::mention::is_mention_of(&sp.text, l, &own) || lit == Some(l));
                lit = if mine { link } else { None };
                if mine {
                    mime::Span { bold: true, color: Some(rgb(t.accent)), background: Some(rgb(t.accent_soft)), ..sp.clone() }
                } else {
                    sp.clone()
                }
            })
            .collect();
        Some(out)
    }
}
