// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin

use super::*;

fn sig() -> Signals {
    Signals {
        oof: Maybe::ok(OofSignal { enabled: false, outside_all: false, external_reply: false, text_hash: 0 }),
        delegates: Maybe::ok(vec![]),
        permissions: Maybe::ok(vec![]),
        hidden_folders: Maybe::ok(vec![]),
        associated_rules: Maybe::ok(vec![]),
    }
}

#[test]
fn a_new_delegate_is_critical() {
    let mut cur = sig();
    cur.delegates = Maybe::ok(vec!["evil@outside.test".into()]);
    let f = audit_signals(Some(&sig()), &cur);
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].severity, Severity::Critical);
    assert!(matches!(&f[0].reason, SignalReason::NewDelegate(a) if a == "evil@outside.test"));
    assert_eq!(f[0].change, Change::Modified);
}

#[test]
fn delegates_at_the_first_audit_are_existing_not_new() {
    let mut cur = sig();
    cur.delegates = Maybe::ok(vec!["assistant@corp.example".into()]);
    let f = audit_signals(None, &cur);
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].change, Change::Existing);
}

#[test]
fn auto_replies_to_everyone_outside_are_critical() {
    let mut cur = sig();
    cur.oof = Maybe::ok(OofSignal { enabled: true, outside_all: true, external_reply: true, text_hash: 7 });
    let f = audit_signals(None, &cur);
    assert!(f.iter().any(|x| matches!(x.reason, SignalReason::OofToEveryoneOutside) && x.severity == Severity::Critical));
    assert!(f.iter().any(|x| matches!(x.reason, SignalReason::OofExternalReply)));
    // Disabled auto-replies: nothing.
    let mut off = sig();
    off.oof = Maybe::ok(OofSignal { enabled: false, outside_all: true, external_reply: true, text_hash: 7 });
    assert!(audit_signals(None, &off).is_empty());
}

#[test]
fn a_changed_auto_reply_is_reported() {
    let mut base = sig();
    base.oof = Maybe::ok(OofSignal { enabled: false, outside_all: false, external_reply: false, text_hash: 1 });
    let mut cur = base.clone();
    cur.oof = Maybe::ok(OofSignal { enabled: true, outside_all: false, external_reply: false, text_hash: 2 });
    let f = audit_signals(Some(&base), &cur);
    assert!(f.iter().any(|x| matches!(x.reason, SignalReason::OofChanged) && x.change == Change::Modified));
}

#[test]
fn open_inbox_permission_is_critical_even_when_it_predates_the_watch() {
    let mut cur = sig();
    cur.permissions = Maybe::ok(vec![PermSignal { folder: "Inbox".into(), user: "Default".into(), level: "Reviewer".into() }]);
    let f = audit_signals(None, &cur);
    assert!(f.iter().any(|x| matches!(&x.reason, SignalReason::OpenPermission { level, .. } if level == "Reviewer")
        && x.severity == Severity::Critical
        && x.change == Change::Existing));
    // Accepted as baseline: not reported again until it changes.
    let f = audit_signals(Some(&cur), &cur);
    assert!(f.is_empty());
}

#[test]
fn a_new_user_permission_is_a_warning() {
    let mut base = sig();
    base.permissions = Maybe::ok(vec![]);
    let mut cur = sig();
    cur.permissions = Maybe::ok(vec![PermSignal { folder: "Inbox".into(), user: "bob@other.test".into(), level: "Editor".into() }]);
    let f = audit_signals(Some(&base), &cur);
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].severity, Severity::Warning);
    assert!(matches!(&f[0].reason, SignalReason::NewPermission { user, .. } if user == "bob@other.test"));
}

#[test]
fn hidden_folders_are_warnings() {
    let mut cur = sig();
    cur.hidden_folders = Maybe::ok(vec!["Secret".into()]);
    let f = audit_signals(None, &cur);
    assert!(f.iter().any(|x| matches!(&x.reason, SignalReason::HiddenFolder(n) if n == "Secret") && x.severity == Severity::Warning));
}

#[test]
fn an_unreadable_signal_produces_no_finding_and_keeps_its_error() {
    let mut cur = sig();
    cur.delegates = Maybe::err("ErrorAccessDenied");
    assert!(audit_signals(None, &cur).is_empty());
    assert_eq!(cur.delegates.error.as_deref(), Some("ErrorAccessDenied"));
}

#[test]
fn associated_rule_items_are_reported_when_read() {
    let mut cur = sig();
    cur.associated_rules = Maybe::ok(vec!["IPM.Rule.Message-1".into()]);
    let f = audit_signals(None, &cur);
    assert!(f.iter().any(|x| x.signal == SignalKind::AssociatedRules && matches!(&x.reason, SignalReason::AssociatedRule(_))));
}

#[test]
fn findings_keys_are_stable() {
    let mut cur = sig();
    cur.delegates = Maybe::ok(vec!["a@b.test".into()]);
    let a = audit_signals(Some(&sig()), &cur);
    let b = audit_signals(Some(&sig()), &cur);
    assert_eq!(a[0].key(), b[0].key());
}

#[test]
fn the_documents_round_trip() {
    let doc = Signals {
        oof: Maybe::ok(OofSignal { enabled: true, outside_all: true, external_reply: false, text_hash: 42 }),
        delegates: Maybe::err("no"),
        ..Default::default()
    };
    let json = serde_json::to_string(&doc).unwrap();
    assert_eq!(serde_json::from_str::<Signals>(&json).unwrap(), doc);
    let st = SignalStates::default();
    assert_eq!(st.get(SignalKind::Oof), super::super::WatchState::NeverRun);
    let json = serde_json::to_string(&st).unwrap();
    assert_eq!(serde_json::from_str::<SignalStates>(&json).unwrap(), st);
}

#[test]
fn a_dangerous_auto_reply_is_reported_once_then_accepted_quiet() {
    let mut cur = sig();
    cur.oof = Maybe::ok(OofSignal { enabled: true, outside_all: true, external_reply: true, text_hash: 9 });
    let f = audit_signals(None, &cur);
    assert!(f.iter().any(|x| matches!(x.reason, SignalReason::OofToEveryoneOutside) && x.change == Change::Existing));
    // Accepted as baseline: not reported again until it changes.
    let f = audit_signals(Some(&cur), &cur);
    assert!(f.is_empty(), "an accepted unchanged auto-reply stays quiet: {f:?}");
    // It changes: reported again as Modified.
    let mut changed = cur.clone();
    changed.oof = Maybe::ok(OofSignal { enabled: true, outside_all: true, external_reply: false, text_hash: 10 });
    let f = audit_signals(Some(&cur), &changed);
    assert!(f.iter().any(|x| x.change == Change::Modified));
}
