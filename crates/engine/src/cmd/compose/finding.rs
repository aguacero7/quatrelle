// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Commands: Find, Replace and Replace All in the message being written (Format Text › Editing),
//! over [`crate::Compose::find`] and its kin. The editor's own box calls those on the message it
//! draws and keeps what they did as one step to undo; these are the same for scripts and agents.
//! Places are counted in characters: block 0 is the message's own text, block `n + 1` the
//! original's block of text `n` under a reply; the subject is a block 0 of its own.

use crate::{FindIn, Finding, Found, QuotePoint, find_text_problem};

use super::*;

pub(super) fn commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("compose.find", "Find", "Message › Format Text › Editing", find)
            .params(r#"{"text": string (one line, at most 255 characters), "matchCase"?: bool, "wholeWord"?: bool, "field"?: "body" (default: the text, and the original under a reply) | "subject", "block"?: number (where to look from: 0 the text, n + 1 the original's block of text n), "at"?: number (the character), "back"?: bool (the one before)} (answers {"found": bool, "field", "block", "from", "to" (characters), "wrapped": bool (it went on from the other end)})"#)
            .when(has_compose),
        CommandSpec::new("compose.replace", "Replace", "Message › Format Text › Editing", replace)
            .params(r#"{"text": string, "with": string (may be empty), "matchCase"?: bool, "wholeWord"?: bool, "field"?: "body" | "subject", "block"?: number, "from"?: number, "to"?: number (what's selected: replaced when it's a find, with the look of what it replaces)} (answers {"replaced": bool, and the next find as compose.find does})"#)
            .when(has_compose),
        CommandSpec::new("compose.replaceAll", "Replace All", "Message › Format Text › Editing", replace_all)
            .params(r#"{"text": string, "with": string, "matchCase"?: bool, "wholeWord"?: bool, "field"?: "body" | "subject"} (answers {"replaced": number, "more": bool (there were more than 10,000: the rest are left)})"#)
            .when(has_compose),
    ]
}

/// What's looked for, and where.
fn finding(v: &Value) -> Result<(Finding, FindIn), CmdError> {
    let text = p::req_str(v, "text")?;
    let f = Finding::new(text, p::bool(v, "matchCase").unwrap_or(false), p::bool(v, "wholeWord").unwrap_or(false))
        .map_err(|why| CmdError::Params(format!("`text`: {why}")))?;
    let within = match p::str(v, "field") {
        None => FindIn::Body,
        Some(name) => FindIn::from_name(name).ok_or_else(|| CmdError::Params(format!("`field` is \"body\" or \"subject\", not {name:?}")))?,
    };
    Ok((f, within))
}

/// What goes in place of a find.
fn replacement(v: &Value) -> Result<&str, CmdError> {
    let with = p::req_str(v, "with")?;
    match find_text_problem(with, true) {
        Some(why) => Err(CmdError::Params(format!("`with`: {why}"))),
        None => Ok(with),
    }
}

fn place(v: &Value, k: &str) -> usize {
    p::u64(v, k).map_or(0, |n| usize::try_from(n).unwrap_or(usize::MAX))
}

fn answer(found: Option<Found>) -> Value {
    match found {
        Some(f) => json!({"found": true, "field": f.within.name(), "block": f.block, "from": f.range.start, "to": f.range.end, "wrapped": f.wrapped}),
        None => json!({"found": false}),
    }
}

fn find(s: &mut Session, v: &Value) -> CmdResult {
    let (f, within) = finding(v)?;
    let c = s.compose.as_ref().ok_or_else(|| CmdError::Disabled("no message is being written".into()))?;
    let at = QuotePoint { block: place(v, "block"), at: place(v, "at") };
    Ok(answer(c.find(&f, within, at, p::bool(v, "back").unwrap_or(false))))
}

fn replace(s: &mut Session, v: &Value) -> CmdResult {
    let (f, within) = finding(v)?;
    let with = replacement(v)?;
    let c = s.compose.as_mut().ok_or_else(|| CmdError::Disabled("no message is being written".into()))?;
    if c.sending {
        return Err(CmdError::Disabled("the message is being sent".into()));
    }
    let (block, from) = (place(v, "block"), place(v, "from"));
    let to = place(v, "to").max(from);
    let done = c.replace_find(&f, within, block, from..to, with);
    let next = c.find(&f, within, done.unwrap_or(QuotePoint { block, at: to }), false);
    let mut out = answer(next);
    out["replaced"] = json!(done.is_some());
    Ok(out)
}

fn replace_all(s: &mut Session, v: &Value) -> CmdResult {
    let (f, within) = finding(v)?;
    let with = replacement(v)?;
    let c = s.compose.as_mut().ok_or_else(|| CmdError::Disabled("no message is being written".into()))?;
    if c.sending {
        return Err(CmdError::Disabled("the message is being sent".into()));
    }
    let (n, more) = c.replace_all(&f, within, with);
    Ok(json!({"replaced": n, "more": more}))
}
