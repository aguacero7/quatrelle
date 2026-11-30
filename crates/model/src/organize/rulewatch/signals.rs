// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! The rule watch's other signals, all read from the server (EWS for now): the automatic
//! replies, the delegates, the Inbox's permissions, hidden or new folders, and — behind a flag —
//! the associated `IPM.Rule.*` items. Pure: `net` fills a [`Signals`], the engine runs
//! [`audit_signals`] against the baseline. No message content is kept anywhere: the auto-reply's
//! text only as a hash, and everything else as names and flags.

use serde::{Deserialize, Serialize};

use super::{Change, Severity};

/// Which signal a finding is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SignalKind {
    Oof,
    Delegates,
    Permissions,
    Folders,
    AssociatedRules,
}

impl SignalKind {
    pub fn code(self) -> &'static str {
        match self {
            SignalKind::Oof => "oof",
            SignalKind::Delegates => "delegates",
            SignalKind::Permissions => "permissions",
            SignalKind::Folders => "folders",
            SignalKind::AssociatedRules => "associatedRules",
        }
    }
}

/// A signal that could be read, or why it couldn't.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Maybe<T> {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ok: Option<T>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl<T> Maybe<T> {
    pub fn ok(v: T) -> Self {
        Self { ok: Some(v), error: None }
    }
    pub fn err(e: impl Into<String>) -> Self {
        Self { ok: None, error: Some(e.into()) }
    }
}

/// The automatic replies, reduced to flags plus a hash of the text (never the text itself).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OofSignal {
    pub enabled: bool,
    /// Replies go to every outside sender, not only known contacts.
    pub outside_all: bool,
    /// An external reply text exists, different from the internal one.
    pub external_reply: bool,
    /// A hash of the reply text, so a change is seen without keeping it.
    pub text_hash: u64,
}

/// One permission on the Inbox: who has it (`Default`, `Anonymous`, or an address) and how much.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermSignal {
    pub folder: String,
    pub user: String,
    pub level: String,
}

/// Everything the watch read from the server this round, each signal with its own error.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Signals {
    #[serde(default)]
    pub oof: Maybe<OofSignal>,
    #[serde(default)]
    pub delegates: Maybe<Vec<String>>,
    #[serde(default)]
    pub permissions: Maybe<Vec<PermSignal>>,
    #[serde(default)]
    pub hidden_folders: Maybe<Vec<String>>,
    /// Experimental: the `IPM.Rule.*` items associated with the Inbox (MFCMAPI-style hidden
    /// rules), read only when the account's document says so.
    #[serde(default)]
    pub associated_rules: Maybe<Vec<String>>,
}

/// What a signal finding says, as data (the interface translates it), never free text from the
/// server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SignalReason {
    /// Automatic replies on, sent to every outside sender.
    OofToEveryoneOutside,
    /// An external reply text exists, and outside senders get it.
    OofExternalReply,
    /// The automatic replies changed since the accepted baseline.
    OofChanged,
    /// A delegate was added (their address).
    NewDelegate(String),
    /// The Inbox grants `Default` or `Anonymous` something (folder, level).
    OpenPermission { folder: String, level: String },
    /// A new user was granted something on the Inbox.
    NewPermission { folder: String, user: String, level: String },
    /// A hidden folder (its name).
    HiddenFolder(String),
    /// A folder became hidden since the baseline.
    NewHiddenFolder(String),
    /// An associated rule item (its subject/entry id).
    AssociatedRule(String),
}

/// One signal worth telling the user about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignalFinding {
    pub signal: SignalKind,
    pub change: Change,
    pub severity: Severity,
    pub reason: SignalReason,
}

impl SignalFinding {
    /// A stable fingerprint, so a finding still there at the next audit is notified only once.
    pub fn key(&self) -> String {
        format!("{}|{:?}|{:?}", self.signal.code(), self.change, self.reason)
    }
}

fn severity_of(_signal: SignalKind, reason: &SignalReason) -> Severity {
    match reason {
        SignalReason::OofToEveryoneOutside | SignalReason::NewDelegate(_) | SignalReason::OpenPermission { .. } => Severity::Critical,
        SignalReason::OofExternalReply
        | SignalReason::OofChanged
        | SignalReason::NewPermission { .. }
        | SignalReason::HiddenFolder(_)
        | SignalReason::NewHiddenFolder(_)
        | SignalReason::AssociatedRule(_) => Severity::Warning,
    }
}

fn diff<T: PartialEq + Clone>(prev: Option<&[T]>, cur: &[T]) -> (Change, Vec<T>, bool) {
    // (change, new entries, anything removed)
    match prev {
        None => (Change::Existing, cur.to_vec(), false),
        Some(p) => {
            let added: Vec<T> = cur.iter().filter(|c| !p.contains(c)).cloned().collect();
            let removed = p.iter().any(|p| !cur.contains(p));
            if added.is_empty() && !removed && p == cur {
                (Change::Existing, Vec::new(), false) // unchanged: caller skips
            } else {
                (Change::Modified, added, removed)
            }
        }
    }
}

/// Compares the signals to the baseline (`None` at the first audit) and returns what is worth
/// reporting. A signal that couldn't be read produces no finding (its state says unavailable);
/// a signal the baseline didn't have yet reports its dangerous parts as `Existing`.
pub fn audit_signals(prev: Option<&Signals>, cur: &Signals) -> Vec<SignalFinding> {
    let mut out = Vec::new();
    let prev_oof = prev.and_then(|p| p.oof.ok.as_ref());
    let prev_del = prev.and_then(|p| p.delegates.ok.as_ref());
    let prev_perm = prev.and_then(|p| p.permissions.ok.as_ref());
    let prev_hidden = prev.and_then(|p| p.hidden_folders.ok.as_ref());
    let prev_assoc = prev.and_then(|p| p.associated_rules.ok.as_ref());

    if let Some(oof) = &cur.oof.ok {
        let mut reasons: Vec<SignalReason> = Vec::new();
        if oof.enabled && oof.outside_all {
            reasons.push(SignalReason::OofToEveryoneOutside);
        }
        if oof.enabled && oof.external_reply && oof.outside_all {
            reasons.push(SignalReason::OofExternalReply);
        }
        let change = match prev_oof {
            None if prev.is_some() => Change::Added,
            Some(p) if p != oof => {
                reasons.push(SignalReason::OofChanged);
                Change::Modified
            }
            _ => Change::Existing,
        };
        // First audit ever: report what is dangerous, as Existing. Once the baseline is
        // accepted, an unchanged auto-reply is not reported again until it changes.
        if prev.is_none() || change != Change::Existing {
            for reason in reasons {
                out.push(SignalFinding { signal: SignalKind::Oof, change, severity: severity_of(SignalKind::Oof, &reason), reason });
            }
        }
    }

    if let Some(del) = &cur.delegates.ok {
        let (change, added, _removed) = diff(prev_del.map(Vec::as_slice), del.as_slice());
        if change == Change::Modified || prev.is_none() {
            for a in &added {
                out.push(SignalFinding {
                    signal: SignalKind::Delegates,
                    change,
                    severity: Severity::Critical,
                    reason: SignalReason::NewDelegate(a.clone()),
                });
            }
        }
    }

    if let Some(perms) = &cur.permissions.ok {
        let (change, added, _removed) = diff(prev_perm.map(Vec::as_slice), perms.as_slice());
        if change == Change::Modified || prev.is_none() {
            for p in &added {
                let reason = if p.user.eq_ignore_ascii_case("default") || p.user.eq_ignore_ascii_case("anonymous") {
                    SignalReason::OpenPermission { folder: p.folder.clone(), level: p.level.clone() }
                } else {
                    SignalReason::NewPermission { folder: p.folder.clone(), user: p.user.clone(), level: p.level.clone() }
                };
                out.push(SignalFinding { signal: SignalKind::Permissions, change, severity: severity_of(SignalKind::Permissions, &reason), reason });
            }
        }
        // Even unchanged, an open Inbox permission is always worth saying (it can predate the
        // watch): reported as Existing at the first audit, then only when it changes.
        if prev.is_none() {
            for p in perms.iter().filter(|p| p.user.eq_ignore_ascii_case("default") || p.user.eq_ignore_ascii_case("anonymous")) {
                let reason = SignalReason::OpenPermission { folder: p.folder.clone(), level: p.level.clone() };
                if !out.iter().any(|f| f.signal == SignalKind::Permissions && f.reason == reason) {
                    out.push(SignalFinding {
                        signal: SignalKind::Permissions,
                        change: Change::Existing,
                        severity: severity_of(SignalKind::Permissions, &reason),
                        reason,
                    });
                }
            }
        }
    }

    if let Some(hidden) = &cur.hidden_folders.ok {
        let (change, added, _removed) = diff(prev_hidden.map(Vec::as_slice), hidden.as_slice());
        if change == Change::Modified || prev.is_none() {
            for name in &added {
                let reason = if prev.is_none() { SignalReason::HiddenFolder(name.clone()) } else { SignalReason::NewHiddenFolder(name.clone()) };
                out.push(SignalFinding { signal: SignalKind::Folders, change, severity: severity_of(SignalKind::Folders, &reason), reason });
            }
        }
    }

    if let Some(assoc) = &cur.associated_rules.ok {
        let (change, added, _removed) = diff(prev_assoc.map(Vec::as_slice), assoc.as_slice());
        if change == Change::Modified || prev.is_none() {
            for id in &added {
                out.push(SignalFinding {
                    signal: SignalKind::AssociatedRules,
                    change,
                    severity: Severity::Warning,
                    reason: SignalReason::AssociatedRule(id.clone()),
                });
            }
        }
    }

    out.sort_by(|a, b| b.severity.cmp(&a.severity).then_with(|| a.signal.cmp(&b.signal)));
    out
}

/// The per-signal state kept in the account's document (rules keeps its own `state` field).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignalStates {
    #[serde(default)]
    pub oof: super::WatchState,
    #[serde(default)]
    pub delegates: super::WatchState,
    #[serde(default)]
    pub permissions: super::WatchState,
    #[serde(default)]
    pub folders: super::WatchState,
    #[serde(default)]
    pub associated_rules: super::WatchState,
}

impl SignalStates {
    pub fn get(&self, kind: SignalKind) -> super::WatchState {
        match kind {
            SignalKind::Oof => self.oof,
            SignalKind::Delegates => self.delegates,
            SignalKind::Permissions => self.permissions,
            SignalKind::Folders => self.folders,
            SignalKind::AssociatedRules => self.associated_rules,
        }
    }
    pub fn set(&mut self, kind: SignalKind, st: super::WatchState) {
        match kind {
            SignalKind::Oof => self.oof = st,
            SignalKind::Delegates => self.delegates = st,
            SignalKind::Permissions => self.permissions = st,
            SignalKind::Folders => self.folders = st,
            SignalKind::AssociatedRules => self.associated_rules = st,
        }
    }
}

#[cfg(test)]
mod tests;
