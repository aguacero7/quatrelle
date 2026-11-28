// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! A calendar sent by mail (Outlook's E-mail Calendar): its appointments over the days chosen,
//! in a calendar file attached to a new message, which the user then addresses and sends. Nothing
//! goes out by itself.
//!
//! What it protects: only the user's own calendars go, never one someone shared with them; the
//! file carries the appointments only, as others may read them. Private ones stay out unless
//! asked for, and so do the appointments' notes and the links to join a meeting online (anyone
//! with one can join); no guest's or organizer's address goes, nor the user's answers, nor what
//! Quatrelle keeps with an appointment for itself (a Teams or Webex meeting's ids, lines it
//! doesn't read, the files kept with it). It's bounded in days, appointments and size.

use quatrelle_model::ical::{self, CalEvent};
use quatrelle_model::pim::{LOCAL, plain_name};

use super::*;

/// The longest stretch of days a calendar is sent for at once (three years).
pub const CALENDAR_MAIL_DAYS: i64 = 3 * 366;
/// The most appointments a calendar sent by mail carries.
pub const CALENDAR_MAIL_EVENTS: usize = 2000;
/// The largest calendar file attached (as an attachment is at most).
const CALENDAR_MAIL_BYTES: usize = 25 << 20;
/// The longest subject given to the message.
const SUBJECT_MAX: usize = 255;

/// What goes of a calendar by mail: its days, `first` to `last` (local days, both included), and
/// whether its private appointments and its appointments' notes and join links go too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MailedDays {
    pub first: i64,
    pub last: i64,
    pub private: bool,
    pub notes: bool,
}

/// An appointment as it goes in a calendar sent to someone: what it is and when (its notes and
/// the link to join it only with `notes`), without whose it is or what's kept with it here.
fn shared_copy(e: &CalEvent, notes: bool) -> CalEvent {
    let (description, join_url, conference) =
        if notes { (e.description.clone(), e.join_url.clone(), e.conference.clone()) } else { (String::new(), String::new(), None) };
    CalEvent {
        description,
        join_url,
        conference,
        organizer: None,
        attendees: Vec::new(),
        my_answer: String::new(),
        webex_id: None,
        teams_meeting_id: None,
        teams_online: false,
        acknowledged: None,
        extra: Vec::new(),
        ..e.clone()
    }
}

impl Session {
    /// Whether a calendar may be sent by mail: one of the user's own, not someone else's shared
    /// with them, a public folder's or one subscribed to by its link.
    pub fn calendar_mailable(&self, account: &str, calendar: &str) -> bool {
        self.pim.get(account).and_then(|p| p.calendars.iter().find(|c| c.id == calendar)).is_some_and(|c| !c.not_own && own_calendar(&c.id))
    }

    /// The calendar file of `calendar` over `days` ([`MailedDays`]): each appointment with an
    /// occurrence in them, whole (a series with its rule and its changed occurrences), as
    /// [`shared_copy`] leaves it. Its file name, its bytes and how many appointments.
    pub fn calendar_file(&self, account: &str, calendar: &str, days: MailedDays) -> Result<(String, Vec<u8>, usize), CmdError> {
        let MailedDays { first, last, private, notes } = days;
        let p = self.pim.get(account).ok_or_else(|| CmdError::Params(format!("no account `{account}`")))?;
        let cal =
            p.calendars.iter().find(|c| c.id == calendar).ok_or_else(|| CmdError::Params(format!("no calendar `{calendar}` in `{account}`")))?;
        // Someone else's calendar, shared with the user, isn't theirs to pass on.
        if !self.calendar_mailable(account, calendar) {
            return Err(CmdError::Disabled("only a calendar of your own is sent by mail".into()));
        }
        if last < first {
            return Err(CmdError::Params("the last day comes before the first".into()));
        }
        if last.saturating_sub(first) >= CALENDAR_MAIL_DAYS {
            return Err(CmdError::Params(format!("a calendar is sent for {CALENDAR_MAIL_DAYS} days at most")));
        }
        let (from, to) = (self.local_midnight(first), self.local_midnight(last.saturating_add(1)));
        let events: Vec<&CalEvent> = p.events.iter().filter(|e| e.calendar == calendar).map(|e| &e.event).collect();
        // The series and appointments that have an occurrence in those days (all-day ones are
        // dates: the window widened by a day each way, then each checked in local time).
        let mut uids: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
        for o in ical::occurrences(&events, from.saturating_sub(86_400), to.saturating_add(86_400)) {
            let Some(e) = events.get(o.event) else { continue };
            let (start, end) = if e.all_day { (self.clock.utc(o.start), self.clock.utc(o.end)) } else { (o.start, o.end) };
            if start >= to || end.max(start.saturating_add(1)) <= from || (e.private && !private) {
                continue;
            }
            uids.insert(e.uid.as_str());
            if uids.len() > CALENDAR_MAIL_EVENTS {
                return Err(CmdError::Failed(format!("more than {CALENDAR_MAIL_EVENTS} appointments: choose fewer days")));
            }
        }
        // Each one whole: the series' changed occurrences go with it (a private one only when
        // private ones do).
        let chosen: Vec<CalEvent> =
            events.iter().filter(|e| uids.contains(e.uid.as_str()) && (private || !e.private)).map(|e| shared_copy(e, notes)).collect();
        let data = ical::write(&chosen, None, self.clock.now).into_bytes();
        if data.len() > CALENDAR_MAIL_BYTES {
            return Err(CmdError::Failed("attachments are limited to 25 MB: choose fewer days".into()));
        }
        let name = if cal.id == LOCAL { String::new() } else { plain_name(&cal.name) };
        let name = quatrelle_mime::sanitize_filename(&format!("{}.ics", if name.is_empty() { "Calendar" } else { name.as_str() }));
        Ok((name, data, uids.len()))
    }

    /// A new message with `calendar`'s appointments over `days` in a calendar file
    /// ([`Session::calendar_file`]), from the calendar's account, `subject` its subject (else the
    /// calendar's name): left for the user to address and send. Where messages aren't written in
    /// a window of their own, Mail shows it. Refused when those days hold no appointment to send.
    pub fn send_calendar_by_mail(&mut self, account: &str, calendar: &str, days: MailedDays, subject: Option<&str>) -> CmdResult {
        let (name, data, count) = self.calendar_file(account, calendar, days)?;
        if count == 0 {
            return Err(CmdError::Disabled("there's no appointment to send on those days".into()));
        }
        let subject: String = plain_name(subject.unwrap_or_default()).chars().take(SUBJECT_MAX).collect();
        let subject = if subject.is_empty() { name.trim_end_matches(".ics").to_string() } else { subject };
        let c = self.new_compose(Some(account))?;
        c.subject = subject;
        c.attachments.push(quatrelle_mime::OutAttachment { name: name.clone(), mime: "text/calendar".into(), data, ..Default::default() });
        let (id, window) = (c.id, c.window);
        if !window {
            self.module = Module::Mail;
        }
        Ok(serde_json::json!({"compose": id, "attached": name, "events": count}))
    }
}
