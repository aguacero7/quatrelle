// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! An email attached to another, as Outlook shows one: formatted as a message reads, previewed
//! in the reading pane (a click) or in a window of its own (a double-click). The pictures sent
//! with it show; those on the web only once asked for, for it alone, and never when the message
//! it came in was encrypted.
use super::*;

/// The most emails attached open in windows of their own at once: the oldest closes for another.
pub(crate) const MAX_ATTACHED_WINDOWS: usize = 8;

/// An email attached to the message read, in a window of its own.
pub(crate) struct AttachedMessage {
    /// The key it's shown under, made from the message it came in and its place there: never
    /// one a sender chooses ([`attached_key`]).
    pub(crate) key: MessageKey,
    pub(crate) parsed: std::sync::Arc<mime::Parsed>,
    /// The message it came in was encrypted: nothing of it loads from the web (EFAIL).
    pub(crate) encrypted: bool,
    /// Brought to the front at its next frame (opened, or opened again).
    pub(crate) raise: bool,
}

/// The key the email attached to message `outer` as its file `index` is shown under: its own,
/// so what it draws (its pictures, its find) isn't taken for that message's.
pub(crate) fn attached_key(outer: &MessageKey, index: usize) -> MessageKey {
    MessageKey { folder: format!("{}\u{1f}attached-{index}", outer.folder), ..outer.clone() }
}

/// Keep the source of the email attached shown under `key`, which its pictures are taken out of:
/// past a few, only those of the windows open stay with it.
pub(crate) fn keep_attached_source(st: &mut UiState, key: MessageKey, raw: std::sync::Arc<[u8]>) {
    if st.attached_sources.len() > MAX_ATTACHED_WINDOWS {
        let open: std::collections::HashSet<&MessageKey> = st.attached_windows.iter().map(|w| &w.key).collect();
        st.attached_sources.retain(|k, _| open.contains(k));
    }
    st.attached_sources.insert(key, raw);
}

/// An email attached in its window: its subject, who wrote it to whom and when, then its body.
pub(crate) fn attached_window(s: &Session, st: &mut UiState, ui: &mut Ui, w: &AttachedMessage, acts: &mut Vec<Action>) {
    let t = st.tokens;
    let p = &w.parsed;
    let subject = if p.subject.trim().is_empty() { tl!("(no subject)").to_string() } else { p.subject.trim().to_string() };
    ui.label(RichText::new(subject).size(20.0).color(t.text));
    ui.add_space(8.0);
    let mut rows = vec![(tl!("From"), p.from.to_string())];
    if !p.to.is_empty() {
        rows.push((tl!("To"), addr::format_list(&p.to)));
    }
    if !p.cc.is_empty() {
        rows.push((tl!("Cc"), addr::format_list(&p.cc)));
    }
    if p.date > 0 {
        rows.push((tl!("Date"), crate::i18n::date(&quatrelle_engine::model::dates::full_time(p.date, &s.clock))));
    }
    egui::Grid::new(("attached-header", w.key.to_id())).num_columns(2).spacing(vec2(10.0, 4.0)).show(ui, |ui| {
        for (k, v) in rows {
            ui.label(RichText::new(k).color(t.dim));
            ui.label(RichText::new(v).color(t.text));
            ui.end_row();
        }
    });
    ui.add_space(6.0);
    ui.separator();
    ui.add_space(6.0);
    attached_message(s, st, ui, &w.key, p, w.encrypted, acts);
}

/// An email attached's body, formatted, under the bar that says its pictures on the web are
/// hidden, with Show pictures (none for one that came in an encrypted message).
pub(super) fn attached_message(
    s: &Session,
    st: &mut UiState,
    ui: &mut Ui,
    key: &MessageKey,
    p: &std::sync::Arc<mime::Parsed>,
    encrypted: bool,
    acts: &mut Vec<Action>,
) {
    let t = st.tokens;
    let allowed = !encrypted && st.attached_pictures.contains(key);
    let on_web = p.images.iter().any(|u| {
        let u = u.to_ascii_lowercase();
        u.starts_with("http://") || u.starts_with("https://")
    });
    if !allowed && !encrypted && on_web {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tl!("Pictures from the web are hidden to protect your privacy.")).color(t.dim));
            if ui.link(tl!("Show pictures")).clicked() {
                acts.push(Action::ShowAttachedPictures { key: key.clone(), parsed: p.clone(), encrypted });
            }
        });
        ui.add_space(6.0);
    }
    crate::reading::body::attached_body(s, st, ui, key, p, allowed, acts);
}
