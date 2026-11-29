// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! Commands: the rooms to book and when people and rooms are free, for a meeting being written
//! (Outlook's Room Finder and Scheduling Assistant), and the calendar's Schedule view.

use super::*;

pub(super) fn commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("calendar.rooms", "Room Finder", "Calendar › Event › Rooms", |s, v| {
            let account = scheduling_account(s, v)?;
            s.request_rooms(&account, p::bool(v, "refresh").unwrap_or(false))
        })
        .params(
            r#"{"account"?: string (an Exchange or Microsoft 365 account asks its server; any other offers the rooms its calendars know), "refresh"?: bool} → {"state": "loading"|"ready"|"failed", "lists": [{"name", "email"}], "rooms": [{"name", "email", "list"}], "fromCalendar": bool}; asked once, the answer kept"#,
        ),
        CommandSpec::new("calendar.availability", "Scheduling Assistant", "Calendar › Event › Scheduling", |s, v| {
            let account = scheduling_account(s, v)?;
            let emails: Vec<String> = match v.get("emails") {
                Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).map(str::to_string).collect(),
                Some(Value::String(x)) => quatrelle_model::addr::parse_list(x)
                    .map_err(|bad| CmdError::Params(format!("not an email address: {bad}")))?
                    .into_iter()
                    .map(|a| a.email)
                    .collect(),
                _ => return Err(CmdError::Params("`emails` is needed: whose availability".into())),
            };
            // A date alone is that whole local day.
            let when = |k: &str, end: bool| -> Option<i64> {
                match p::str(v, k) {
                    Some(x) => parse_local(x, &s.clock).map(|(t, all_day)| if all_day { s.clock.utc(t + if end { 86_400 } else { 0 }) } else { t }),
                    None => p::i64(v, k),
                }
            };
            let from = when("from", false).ok_or_else(|| CmdError::Params("`from` is needed (YYYY-MM-DD[THH:MM] or Unix seconds)".into()))?;
            let to = when("to", true).unwrap_or_else(|| from.saturating_add(86_400));
            s.request_availability(&account, &emails, from, to, p::bool(v, "refresh").unwrap_or(false))
        })
        .params(
            r#"{"emails": [string] | "a@x, Name <b@y>" (people and rooms), "from": "YYYY-MM-DD[THH:MM]" | Unix seconds, "to"?: … (default: a day after from; two months at most), "account"?: string, "refresh"?: bool} → each one's state (loading|ready|failed) and busy stretches [{"start", "end", "kind": "busy"|"tentative"|"outOfOffice"|"workingElsewhere"|"noData", "subject"}]; asked once per window, the answer kept"#,
        ),
        CommandSpec::new("calendar.schedule", "Schedule view", "Calendar › View › Schedule view", |s, v| {
            // Everything checked before anything changes.
            let group = match v.get("group") {
                None => None,
                Some(Value::Null) => Some(None),
                Some(Value::String(g)) if g.trim().is_empty() => Some(None),
                Some(Value::String(g)) => Some(Some(g.as_str())),
                Some(_) => return Err(CmdError::Params("`group` is a calendar group's name, or null for the calendars shown".into())),
            };
            let days = match v.get("days") {
                None => 1,
                Some(n) => n
                    .as_i64()
                    .filter(|n| (1..=crate::SCHEDULE_DAYS_MAX).contains(n))
                    .ok_or_else(|| CmdError::Params(format!("`days` is 1 to {}", crate::SCHEDULE_DAYS_MAX)))?,
            };
            if let Some(d) = p::str(v, "date").map(str::trim).filter(|d| !d.is_empty() && *d != "today") {
                parse_local(d, &quatrelle_model::dates::Clock::default()).ok_or_else(|| CmdError::Params(format!("`{d}` is not a date (YYYY-MM-DD)")))?;
            }
            if let Some(group) = group {
                s.open_schedule_group(group.map(|g| (p::str(v, "account"), g)))?;
            }
            s.request_schedule(p::str(v, "date"), days, p::bool(v, "refresh").unwrap_or(false))
        })
        .params(
            r#"{"group"?: string (a calendar group: its members are the rows; kept for next time) | null (the calendars shown are), "account"?: string (whose group; default: the first with it), "date"?: "YYYY-MM-DD"|"today" (default: the day shown), "days"?: 1 to 31 (default 1), "refresh"?: bool (free/busy asked again)} → {"date", "days", "from", "to", "group": {"account", "name"}|null, "more": rows past the 50 drawn, "rows": [{"name", "account", "calendar", "email", "own", "room", "source": "events"|"freeBusy", "state": "ready"|"loading"|"late"|"failed"|"cantAsk"|"noAddress", "error"?, "busy": [{"start", "end", "kind", "subject"?, "uid"?, "allDay"?}]}]}; the free/busy of rows whose appointments aren't here asked of their server; nothing opened (calendar.view {"mode": "schedule"} shows it)"#,
        ),
    ]
}

/// The account whose server (or calendars) answer: the one named, else the one on screen when
/// it has an Exchange server, else the first that has one, else the one on screen.
fn scheduling_account(s: &Session, v: &Value) -> Result<String, CmdError> {
    if let Some(a) = p::str(v, "account") {
        return if s.account(a).is_some() { Ok(a.to_string()) } else { Err(CmdError::Params(format!("no account `{a}`"))) };
    }
    let exchange = |a: &&crate::AccountState| a.config.ews.is_some() || a.config.graph.is_some();
    s.current_account()
        .filter(exchange)
        .or_else(|| s.accounts.iter().find(exchange))
        .or_else(|| s.current_account())
        .map(|a| a.config.id.clone())
        .ok_or_else(|| CmdError::Disabled("add an account first".into()))
}
