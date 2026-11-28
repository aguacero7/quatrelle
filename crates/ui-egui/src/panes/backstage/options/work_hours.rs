// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! File › Options › Calendar › Working hours: when the working day starts and ends, by the half
//! hour (`calendar.workHours`), which the calendar's View › Working hours shows alone.

use quatrelle_engine::{WORK_STEP, time_of_day_text};

use super::*;

/// The setting's row: from one time to another, each picked in a list by the half hour; a start
/// only before the end, an end only after the start.
pub(super) fn work_hours(ui: &mut Ui, s: &Session, t: &Tokens, acts: &mut Vec<Action>) {
    let (start, end) = s.prefs.calendar_look.work_hours();
    let about = tl!("Calendar › View › Working hours shows only these; the rest of the day is there again once it's off");
    setting_row(ui, t, false, name(t, tl!("Working hours")), Some(note(t, about)), |ui| {
        ui.horizontal(|ui| {
            let steps: Vec<u16> = (0..=24 * 60 / WORK_STEP).map(|i| i * WORK_STEP).collect();
            egui::ComboBox::from_id_salt("options-work-start").width(80.0).selected_text(time_of_day_text(start)).show_ui(ui, |ui| {
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    for m in steps.iter().copied().filter(|m| *m < end) {
                        if ui.selectable_label(m == start, time_of_day_text(m)).clicked() {
                            acts.push(Action::Run("calendar.workHours", json!({"start": time_of_day_text(m)})));
                        }
                    }
                });
            });
            ui.label(RichText::new(tl!("to")).color(t.dim));
            egui::ComboBox::from_id_salt("options-work-end").width(80.0).selected_text(time_of_day_text(end)).show_ui(ui, |ui| {
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    for m in steps.iter().copied().filter(|m| *m > start) {
                        if ui.selectable_label(m == end, time_of_day_text(m)).clicked() {
                            acts.push(Action::Run("calendar.workHours", json!({"end": time_of_day_text(m)})));
                        }
                    }
                });
            });
        });
    });
}
