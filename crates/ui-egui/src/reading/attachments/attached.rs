// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! An email attached to another, as Outlook shows one: formatted as a message reads, previewed
//! in the reading pane (a click) or read apart in a window of its own (a double-click; a message
//! file opened too: [`quatrelle_engine::Loose`]). The pictures sent with it show; those on the
//! web only once asked for, for it alone, and never when the message it came in was encrypted.
use super::*;

pub(crate) use quatrelle_engine::attached_key;

/// Previews kept with their source at most: past it, those are let go.
const SOURCES_KEPT: usize = 8;

/// Keep the source of the email attached previewed under `key`, which its pictures are taken out
/// of (one read apart has its own in the session).
pub(crate) fn keep_attached_source(st: &mut UiState, key: MessageKey, raw: std::sync::Arc<[u8]>) {
    if st.attached_sources.len() >= SOURCES_KEPT {
        st.attached_sources.clear();
    }
    st.attached_sources.insert(key, raw);
}

/// A message read apart, in its window: its subject, who wrote it to whom and when, its files,
/// then its body.
pub(crate) fn attached_window(s: &Session, st: &mut UiState, ui: &mut Ui, l: &quatrelle_engine::Loose, acts: &mut Vec<Action>) {
    let t = st.tokens;
    let p = &l.parsed;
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
    egui::Grid::new(("attached-header", l.key.to_id())).num_columns(2).spacing(vec2(10.0, 4.0)).show(ui, |ui| {
        for (k, v) in rows {
            ui.label(RichText::new(k).color(t.dim));
            ui.label(RichText::new(v).color(t.text));
            ui.end_row();
        }
    });
    // Its files: a click opens one (an email attached in a window of its own too), its menu
    // saves it.
    let files: Vec<&mime::AttachmentInfo> = p.attachments.iter().filter(|a| !a.inline).collect();
    if !files.is_empty() {
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            for a in files {
                let chip = egui::Button::new((widgets::menu_icon(Some(kind_icon(a.kind()))), format!("{}  {}", a.name, widgets::human_size(a.size))));
                let resp = ui.add(chip);
                let open = || Action::OpenLooseAttachment { key: l.key.clone(), index: a.index };
                if resp.clicked() {
                    acts.push(open());
                }
                resp.context_menu(|ui| {
                    if ui.button(tl!("Open")).clicked() {
                        acts.push(open());
                        ui.close();
                    }
                    if ui.button(tl!("Save as…")).clicked() {
                        acts.push(Action::SaveLooseAttachment { key: l.key.clone(), index: a.index });
                        ui.close();
                    }
                });
            }
        });
    }
    ui.add_space(6.0);
    ui.separator();
    ui.add_space(6.0);
    attached_message(s, st, ui, &l.key, p, l.encrypted, acts);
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
