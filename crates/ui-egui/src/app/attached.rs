// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Emails attached to a message, each in a window of its own, as Outlook opens one (a
//! double-click on it): formatted as a message reads, read only. Each opens where the last one
//! was, at its size.

use crate::*;

use super::guarded_window;

impl MailApp {
    /// Each email attached opened, in a native window (in the browser, a window in the page).
    pub(crate) fn attached_windows(&mut self, ctx: &egui::Context, acts: &mut Vec<Action>) {
        if self.ui.attached_windows.is_empty() {
            return;
        }
        let t = self.ui.tokens;
        let mut windows = std::mem::take(&mut self.ui.attached_windows);
        let (session, st) = (&self.session, &mut self.ui);
        // A panic in a window's drawing is kept for the whole pass, and said once it's over.
        let mut caught = None;
        let mut closed = Vec::new();
        for w in &mut windows {
            let subject = if w.parsed.subject.trim().is_empty() { tl!("(no subject)").to_string() } else { w.parsed.subject.trim().to_string() };
            let id = egui::ViewportId::from_hash_of(("attached-window", w.key.to_id()));
            let mut builder = crate::os_window().with_title(tf!("{subject} – Message", subject = subject)).with_min_inner_size([480.0, 360.0]);
            // Where the last one was, and its size: at its opening only (see `first_frame`).
            if first_frame(ctx, id) {
                builder = match st.places.get("attached") {
                    Some(p) => p.apply(builder),
                    None => builder.with_inner_size([900.0, 760.0]),
                };
            }
            let close = ctx.show_viewport_immediate(id, builder, |ui, _| {
                guarded_window(&mut caught, || {
                    let mut place = st.places.get("attached").copied();
                    super::windows::after_open(ui, place);
                    trace_window(ui, "attached");
                    super::windows::WindowPlace::note(&mut place, ui);
                    if let Some(p) = place {
                        st.places.insert("attached".into(), p);
                    }
                    if std::mem::take(&mut w.raise) {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    let mut closing = ui.input(|i| i.viewport().close_requested() || i.key_pressed(Key::Escape));
                    // Drawn inside the page (the browser), the window has no title bar.
                    if ui.ctx().embed_viewports() {
                        egui::Panel::top(egui::Id::unique(("attached-window-bar", w.key.to_id())))
                            .frame(egui::Frame::new().fill(t.chrome).inner_margin(Margin::symmetric(8, 6)).stroke(egui::Stroke::new(1.0, t.border)))
                            .show(ui, |ui| {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if widgets::tool_button(ui, Icon::Close, "Close", &t, true).clicked() {
                                        closing = true;
                                    }
                                });
                            });
                    }
                    egui::CentralPanel::default().frame(egui::Frame::new().fill(t.surface).inner_margin(Margin::same(16))).show(ui, |ui| {
                        egui::ScrollArea::vertical().auto_shrink(false).id_salt(("attached-window", w.key.to_id())).show(ui, |ui| {
                            crate::reading::attached_window(session, st, ui, w, acts);
                        });
                    });
                    closing
                })
            });
            // Panicked: the window is closed (it holds nothing of its own to keep).
            if close.unwrap_or(true) {
                super::windows::forget_open(ctx, id);
                closed.push(w.key.clone());
            }
        }
        windows.retain(|w| !closed.contains(&w.key));
        for key in &closed {
            self.ui.attached_sources.remove(key);
        }
        // (None opened while drawing; any would come after.)
        windows.append(&mut self.ui.attached_windows);
        self.ui.attached_windows = windows;
        self.window_drawn(ctx, caught);
    }
}
