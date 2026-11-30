// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! The calendars shown saved as a new calendar group (Outlook's Save as New Calendar Group): the
//! group made on the account's server, and each of the account's calendars shown moved into it,
//! as a drag in the side pane moves one. Only where the server moves calendars between groups
//! (Exchange); the account's main calendar stays in My Calendars, and someone else's opened by
//! their address goes in as Outlook adds one from the address book.

use super::*;

impl Session {
    /// The calendars of `account` shown in the calendar that a new group of it can take: all but
    /// the main one (someone else's opened by their address among them).
    pub fn calendars_for_new_group(&self, account: &str) -> Vec<&CalendarInfo> {
        if !self.pim.contains_key(account) {
            return Vec::new();
        }
        self.ordered_calendars(account).into_iter().filter(|c| !c.main && self.calendar_shown(account, &c.id)).collect()
    }

    /// Make a calendar group called `name` in `account` and move into it the account's calendars
    /// shown ([`Session::calendars_for_new_group`]): here at once, on the server through the
    /// journal. Refused, with nothing made, where the server can't move calendars between groups
    /// or none of them can go.
    pub fn save_calendar_group(&mut self, account: &str, name: &str) -> CmdResult {
        if self.account(account).is_none() {
            return Err(CmdError::Params(format!("no account `{account}`")));
        }
        self.calendar_group_move(account).map_err(|r| CmdError::Disabled(r.reason().into()))?;
        let going: Vec<String> = self.calendars_for_new_group(account).into_iter().map(|c| c.id.clone()).collect();
        if going.is_empty() {
            return Err(CmdError::Disabled("none of this account's calendars shown can go into a group: show them first".into()));
        }
        let made = self.create_calendar_group(account, name)?;
        let group = made.get("group").and_then(serde_json::Value::as_str).unwrap_or(name).to_string();
        let (mut moved, mut stayed) = (Vec::new(), Vec::new());
        for calendar in going {
            match self.move_calendar_to_group(account, &calendar, &group) {
                Ok(_) => moved.push(calendar),
                Err(e) => stayed.push(serde_json::json!({"calendar": calendar, "why": e.to_string()})),
            }
        }
        Ok(serde_json::json!({"account": account, "group": group, "moved": moved, "stayed": stayed}))
    }
}
