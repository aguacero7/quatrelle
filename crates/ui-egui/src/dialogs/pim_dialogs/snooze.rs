// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! Snooze › Choose a date…: the messages selected come back at a time of the user's own (issue
//! #274: only the menu's four times were offered).

use quatrelle_engine::model::organize::SnoozeUntil;

use super::*;

/// The messages selected being snoozed to a day and time typed or picked.
#[derive(Clone, Debug)]
pub struct SnoozeForm {
    pub subject: String,
    /// Local `YYYY-MM-DD`, as the date box keeps it.
    pub date: String,
    /// The time as typed (`HH:MM`).
    pub time: String,
}

impl SnoozeForm {
    /// The form for the messages selected, at the menu's Tomorrow to begin with.
    pub fn for_selection(s: &Session) -> Option<SnoozeForm> {
        let n = s.selected_iter().count();
        let first = s.selected_iter().next()?;
        let at = SnoozeUntil::Tomorrow.at(&s.clock);
        Some(SnoozeForm {
            subject: if n > 1 { tf!("{n} messages selected", n = n) } else { first.subject.clone() },
            date: local_date(at, s),
            time: local_time(at, s),
        })
    }

    /// The time as `mail.snooze` takes it, and whether it's still to come; `None` while what's
    /// typed isn't a date and time.
    pub fn at(&self, s: &Session) -> Option<(String, bool)> {
        let when = format!("{}T{}", self.date.trim(), self.time.trim());
        let (t, _) = quatrelle_engine::parse_local(&when, &s.clock)?;
        Some((when, s.clock.utc(t) > s.clock.now))
    }
}

pub fn snooze(ui: &mut Ui, f: &mut SnoozeForm, s: &Session, t: &Tokens, acts: &mut Vec<Action>) -> bool {
    ui.set_width(420.0);
    form_header(ui, t, Ok(Icon::Clock), "Snooze");
    let subject = if f.subject.trim().is_empty() { tl!("(no subject)") } else { f.subject.as_str() };
    ui.add(egui::Label::new(RichText::new(subject).color(t.dim)).truncate());
    ui.add_space(6.0);
    let today = dates::today(&s.clock);
    form_row(ui, t, true, Some(Icon::Clock), "Until", |ui| {
        super::pickers::date(ui, t, "snooze-date", &mut f.date, today);
        super::pickers::time(ui, t, &mut f.time);
    });
    let at = f.at(s);
    if at.as_ref().is_some_and(|(_, ahead)| !ahead) {
        ui.label(RichText::new(tl!("Pick a time in the future.")).color(t.danger).small());
    }
    footer_rule(ui, t);
    let mut keep = true;
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 32.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let ready = at.as_ref().filter(|(_, ahead)| *ahead);
        if (widgets::accent_button(ui, Icon::Clock, "Snooze", t, ready.is_some()).clicked() || (ready.is_some() && crate::dialogs::enter(ui)))
            && let Some((when, _)) = ready
        {
            acts.push(Action::Run("mail.snooze", json!({"at": when})));
            keep = false;
        }
        if ui.button(tl!("Cancel")).clicked() {
            keep = false;
        }
    });
    keep
}
