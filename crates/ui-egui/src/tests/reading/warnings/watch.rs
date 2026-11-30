// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! UI tests: the mailbox-watch banner at the top of the reading pane — shown when the account
//! has an unaccepted finding, with its buttons, and gone once accepted.

use super::senders::{SIZE, deliver, spoken};
use super::*;

const IBAN_1: &str = "FR7630006000011234567890189";
const IBAN_2: &str = "FR1420041010050500013M02606";

/// A message from the supplier delivered and its source applied, so the fraud watch reads it.
fn deliver_iban(a: &mut MailApp, uid: u32, text: &str) -> MessageKey {
    let key = deliver(a, uid, ("Supplier Billing", "billing@supplier.example"), "Invoice", text);
    let d = quatrelle_engine::mime::Draft { subject: "Invoice".into(), body: text.into(), ..Default::default() };
    let raw = quatrelle_engine::mime::build(
        &d,
        &quatrelle_engine::model::EmailAddress::new("Supplier Billing", "billing@supplier.example"),
        NOW,
        &format!("<watch{uid}@x>"),
    )
    .unwrap();
    a.session.apply(MailEvent::Body { key: key.clone(), raw });
    key
}

#[test]
fn the_watch_banner_shows_the_finding_and_its_buttons_until_accepted() {
    let (mut a, dir) = app("watch-banner");
    let _ = &dir;
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    // First message: the IBAN becomes the baseline, no banner.
    let key = deliver_iban(&mut a, 9900, &format!("Pay on {IBAN_1}"));
    a.run("folder.open", json!({"account": "sample", "folder": "INBOX"}));
    a.run("list.open", json!({"key": key.to_id()}));
    frame(&ctx, &mut a, vec![]);
    let said = spoken(&ctx, &mut a, SIZE);
    assert!(!said.iter().any(|s| s.contains("signs of compromise")), "no banner for the baseline: {said:?}");
    // A new IBAN with the change words: the banner, with its buttons.
    deliver_iban(&mut a, 9901, &format!("Changement de coordonnées bancaires : {IBAN_2}"));
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![]);
    let said = spoken(&ctx, &mut a, SIZE);
    assert!(said.iter().any(|s| s.contains("signs of compromise")), "the banner shows: {said:?}");
    assert!(said.iter().any(|s| s == "This is me"), "the accept button is there: {said:?}");
    assert!(said.iter().any(|s| s == "Confirm by phone"), "the phone button is there: {said:?}");
    // Accept: the banner is gone.
    a.run("security.rules.accept", json!({"account": "sample"}));
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![]);
    let said = spoken(&ctx, &mut a, SIZE);
    assert!(!said.iter().any(|s| s.contains("signs of compromise")), "accepted: no banner: {said:?}");
}

/// The banner's report is worked out again only when the watch changes, not at every frame of the
/// reading pane (it copied the journal and the vanished messages each time).
#[test]
fn the_watch_report_is_kept_till_the_watch_changes() {
    let (mut a, dir) = app("watch-snapshot");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let first = crate::reading::watch::snapshot(&ctx, &a.session, "sample");
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![]);
    let kept = crate::reading::watch::snapshot(&ctx, &a.session, "sample");
    assert!(std::sync::Arc::ptr_eq(&first, &kept), "the same report, kept");
    // A message read by the fraud watch: the report is worked out again.
    deliver_iban(&mut a, 9910, &format!("Pay on {IBAN_1}"));
    let after = crate::reading::watch::snapshot(&ctx, &a.session, "sample");
    assert!(!std::sync::Arc::ptr_eq(&first, &after), "changed: worked out again");
    let _ = std::fs::remove_dir_all(dir);
}

/// A rule that looks like an intruder's: the banner says it in the interface's words (« Critical »,
/// never « critical »), and its « Delete the rule » asks first, naming it, nothing deleted yet.
#[test]
fn deleting_a_rule_from_the_banner_asks_first_naming_it() {
    use quatrelle_engine::model::organize::rulewatch::{Action as RuleAction, Condition, Rule};
    let (mut a, dir) = app("watch-delete-rule");
    let ctx = egui::Context::default();
    let rule = Rule {
        id: "R1".into(),
        name: "Cleanup".into(),
        enabled: true,
        unsupported: false,
        conditions: vec![Condition::SubjectContains(vec!["facture".into()])],
        actions: vec![RuleAction::Forward(vec!["x@evil.test".into()]), RuleAction::Delete],
    };
    a.session.apply(MailEvent::ServerRules {
        account: "sample".into(),
        ids: Vec::new(),
        others: Vec::new(),
        cleared: Vec::new(),
        error: None,
        watch: vec![rule],
    });
    let key = a.session.list.first().map(|m| m.key.clone()).expect("a message");
    a.run("list.open", json!({"key": key.to_id()}));
    let line = "Critical — the rule “Cleanup” looks like an intruder's";
    assert!(settled_text_at(&ctx, &mut a, line, SIZE).is_some(), "the banner says it in words");
    let delete = settled_text_at(&ctx, &mut a, "Delete the rule", SIZE).expect("its Delete");
    click_at(&ctx, &mut a, delete, 1, SIZE);
    match &a.ui.dialog {
        Some(Dialog::ConfirmDeleteServerRule { account, id, name, back }) => {
            assert_eq!((account.as_str(), id.as_str(), name.as_str(), *back), ("sample", "R1", "Cleanup", false));
        }
        _ => panic!("asked first"),
    }
    assert!(settled_text_at(&ctx, &mut a, "Delete the rule “Cleanup” from the server?", SIZE).is_some(), "the rule named");
    let _ = std::fs::remove_dir_all(dir);
}
