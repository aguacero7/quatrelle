// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Engine tests: the client-side fraud watch — IBANs in incoming and outgoing mail, and
//! messages that vanish from the server without a local action.

use super::watch::session_with_account;
use super::*;

const IBAN_1: &str = "FR7630006000011234567890189";
const IBAN_2: &str = "FR1420041010050500013M02606";

fn body(key: &quatrelle_model::MessageKey, from: &str, text: &str) -> Event {
    let raw = format!("From: {from}\r\nSubject: invoice\r\nMessage-ID: <f{}>\r\n\r\n{text}\r\n", key.uid);
    Event::Body { key: key.clone(), raw: raw.into_bytes() }
}

fn fraud_notices(s: &Session) -> Vec<String> {
    s.notices.iter().map(|n| n.template.to_string()).filter(|t| t.contains("bank") || t.contains("disappeared")).collect()
}

/// A new IBAN from a known correspondent is notified once and journaled; the first IBAN of a
/// new correspondent is the baseline.
#[test]
fn a_new_iban_from_a_known_correspondent_notifies_once_and_critical_when_it_asks() {
    let (mut s, account) = session_with_account("fraud-iban");
    let key = quatrelle_model::MessageKey { account: account.clone(), folder: "INBOX".into(), validity: 1, uid: 1 };
    // First message from the supplier: baseline, no notice.
    s.apply(body(&key, "billing@supplier.example", &format!("Payez sur {IBAN_1}")));
    assert!(fraud_notices(&s).is_empty(), "the first IBAN is the baseline: {:?}", fraud_notices(&s));
    // Same IBAN again: nothing.
    s.apply(body(&key, "billing@supplier.example", &format!("Rappel: {IBAN_1}")));
    assert!(fraud_notices(&s).is_empty());
    // A new IBAN, without the change words: a warning, once.
    s.apply(body(&key, "billing@supplier.example", &format!("Nouveau compte: {IBAN_2}")));
    assert_eq!(fraud_notices(&s).len(), 1);
    assert!(fraud_notices(&s)[0].contains("new bank account number"));
    assert!(s.notices.last().is_some_and(|n| !n.critical), "a warning isn't critical");
    s.apply(body(&key, "billing@supplier.example", &format!("Nouveau compte: {IBAN_2}")));
    assert_eq!(fraud_notices(&s).len(), 1, "notified once");
    // A new IBAN with the change words: critical.
    let iban_3 = "DE89370400440532013000";
    s.apply(body(&key, "billing@supplier.example", &format!("Changement de coordonnées bancaires: {iban_3}")));
    let n = fraud_notices(&s);
    assert_eq!(n.len(), 2);
    assert!(n[1].contains("asks for a change of bank details"), "{n:?}");
    assert!(s.notices.last().is_some_and(|n| n.critical), "asking for the change is critical");
    // The report carries them, the journal too, and no IBAN is anywhere in the documents.
    let report = s.run("security.fraud.report", &json!({"account": account})).unwrap();
    assert_eq!(report["findings"].as_array().unwrap().len(), 2);
    let journal = s.run("security.rules.journal", &json!({"account": account})).unwrap();
    assert!(journal["entries"].as_array().unwrap().iter().any(|e| e["ruleName"] == "iban"));
    let store = s.store.clone().unwrap();
    let doc: serde_json::Value = store.load_account_doc_strict(&account, "fraudwatch.json").unwrap();
    let raw = serde_json::to_string(&doc).unwrap();
    assert!(!raw.contains(IBAN_1) && !raw.contains(IBAN_2), "no full IBAN in the document");
    // Another correspondent's first IBAN is its own baseline.
    s.apply(body(&key, "other@supplier.example", IBAN_1));
    assert_eq!(fraud_notices(&s).len(), 2);
}

/// An outgoing message with an IBAN never sent before warns; the message is not held.
#[test]
fn an_outgoing_iban_never_sent_warns_once() {
    let (mut s, account) = session_with_account("fraud-outgoing");
    s.iban_outgoing(&account, &format!("Please pay on {IBAN_1}"), "");
    assert_eq!(fraud_notices(&s).len(), 1);
    assert!(fraud_notices(&s)[0].contains("never sent before"));
    s.iban_outgoing(&account, &format!("Again {IBAN_1}"), "");
    assert_eq!(fraud_notices(&s).len(), 1, "recorded as sent");
}

/// A sync's removals the user didn't make are recorded as vanishings (never said for the
/// Inbox: mail is deleted on other devices); a local delete is not one.
#[test]
fn vanished_messages_are_recorded_unless_removed_locally() {
    let (mut s, account) = session_with_account("fraud-vanished");
    let change = quatrelle_model::ListChange { validity: 1, upserts: vec![], removed: vec![5, 6], count: 0, print: 0 };
    s.apply(Event::FolderSynced { account: account.clone(), folder: "INBOX".into(), change: Box::new(change) });
    assert!(fraud_notices(&s).is_empty());
    let report = s.run("security.fraud.report", &json!({"account": account})).unwrap();
    assert_eq!(report["vanished"].as_array().unwrap().len(), 2);
    // A removal the user made (a move) is not a vanishing.
    s.note_local_removal(&account, "INBOX", 9);
    let change = quatrelle_model::ListChange { validity: 1, upserts: vec![], removed: vec![9], count: 0, print: 0 };
    s.apply(Event::FolderSynced { account: account.clone(), folder: "INBOX".into(), change: Box::new(change) });
    let report = s.run("security.fraud.report", &json!({"account": account})).unwrap();
    assert_eq!(report["vanished"].as_array().unwrap().len(), 2, "the user's own move isn't a vanishing");
}

/// The watch switches (File › Info › Security): on by default; off, the periodic read stops but
/// an explicit audit still works, and the fraud scan stops too.
#[test]
fn the_watch_switches_gate_the_periodic_reads_and_the_fraud_scan() {
    let (mut s, account) = session_with_account("watch-switches");
    // On by default.
    assert_eq!(s.run("security.watch.rules", &json!({})).unwrap()["watchServerRules"], true);
    assert_eq!(s.run("security.watch.fraud", &json!({})).unwrap()["watchFraud"], true);
    // Rules off: the tick queues nothing, an explicit audit still does.
    s.run("security.watch.rules", &json!({"on": false})).unwrap();
    s.apply(Event::Status { account: account.clone(), status: SyncStatus::Online { at: NOW } });
    s.tick();
    assert!(
        !s.take_jobs().iter().any(|j| matches!(j, quatrelle_model::Job::AuditRules { .. } | quatrelle_model::Job::AuditSignals { .. })),
        "off: no periodic read"
    );
    s.run("security.rules.audit", &json!({"account": account.clone()})).unwrap();
    assert!(s.take_jobs().iter().any(|j| matches!(j, quatrelle_model::Job::AuditRules { .. })), "an explicit audit still works when off");
    // Fraud off: no scan, no finding.
    s.run("security.watch.fraud", &json!({"on": false})).unwrap();
    s.iban_outgoing(&account, "Pay on FR7630006000011234567890189", "");
    assert!(fraud_notices(&s).is_empty(), "off: nothing is scanned");
    // Back on: the scan runs again.
    s.run("security.watch.fraud", &json!({"on": true})).unwrap();
    s.iban_outgoing(&account, "Pay on FR7630006000011234567890189", "");
    assert_eq!(fraud_notices(&s).len(), 1);
    // And the settings round-trip through the saved prefs: off is saved, on (the default) isn't.
    s.run("security.watch.fraud", &json!({"on": false})).unwrap();
    s.run("security.watch.rules", &json!({"on": false})).unwrap();
    let saved = serde_json::to_string(&s.prefs).unwrap();
    assert!(saved.contains("\"watchFraud\":false") && saved.contains("\"watchServerRules\":false"), "{saved}");
    let fresh = serde_json::to_string(&crate::Prefs::default()).unwrap();
    assert!(!fresh.contains("watchFraud") && !fresh.contains("watchServerRules"), "on by default isn't saved: {fresh}");
    let back: crate::Prefs = serde_json::from_str(&saved).unwrap();
    assert!(!back.watch_fraud && !back.watch_server_rules);
    let back_default: crate::Prefs = serde_json::from_str(&fresh).unwrap();
    assert!(back_default.watch_fraud && back_default.watch_server_rules, "a saved prefs without the fields reads as on");
}

/// Folders as the server lists them: the Inbox and Sent Items.
fn with_sent(s: &mut Session, account: &str) {
    let folder = |path: &str, role: FolderRole| quatrelle_model::Folder {
        account: account.to_string(),
        path: path.into(),
        role,
        selectable: true,
        ..Default::default()
    };
    s.apply(Event::Folders {
        account: account.to_string(),
        folders: vec![folder("INBOX", FolderRole::Inbox), folder("Sent Items", FolderRole::Sent)],
    });
}

/// A sync's change to `folder`: messages come, numbers gone.
fn synced(s: &mut Session, account: &str, folder: &str, upserts: Vec<Summary>, removed: Vec<u32>) {
    let change = quatrelle_model::ListChange { validity: 1, upserts, removed, count: 0, print: 0 };
    s.apply(Event::FolderSynced { account: account.to_string(), folder: folder.into(), change: Box::new(change) });
}

/// A message of Sent Items, sent at `date`.
fn sent(account: &str, uid: u32, date: i64) -> Summary {
    let key = quatrelle_model::MessageKey { account: account.into(), folder: "Sent Items".into(), validity: 1, uid };
    Summary { key, subject: "Order".into(), date, ..Default::default() }
}

/// What a mailbox does every day isn't an alarm: mail read and deleted on the phone, old sent
/// mail taken away by an archiving or a retention policy. Only recent sent mail vanishing in a
/// burst is said, as a warning (deleting it on another device looks the same), and once.
#[test]
fn only_recent_sent_mail_vanishing_in_a_burst_is_said_and_as_a_warning() {
    let (mut s, account) = session_with_account("fraud-vanished-everyday");
    with_sent(&mut s, &account);
    // Read and deleted on the phone.
    synced(&mut s, &account, "INBOX", vec![], vec![5, 6]);
    // Ten messages sent over a year ago, taken away together.
    synced(&mut s, &account, "Sent Items", (1..=10).map(|u| sent(&account, u, NOW - 400 * 86_400)).collect(), vec![]);
    synced(&mut s, &account, "Sent Items", vec![], (1..=10).collect());
    assert!(fraud_notices(&s).is_empty(), "everyday removals are no alarm: {:?}", fraud_notices(&s));
    let report = s.run("security.fraud.report", &json!({"account": account})).unwrap();
    assert!(report["findings"].as_array().unwrap().is_empty(), "nothing for the banner: {report}");
    // Six messages sent in the last minutes, vanishing one by one within the hour.
    synced(&mut s, &account, "Sent Items", (20..26).map(|u| sent(&account, u, NOW - 600)).collect(), vec![]);
    for u in 20..26 {
        synced(&mut s, &account, "Sent Items", vec![], vec![u]);
    }
    let n = fraud_notices(&s);
    assert_eq!(n.len(), 1, "one notice for the burst: {n:?}");
    let report = s.run("security.fraud.report", &json!({"account": account})).unwrap();
    let findings = report["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1, "{report}");
    assert_eq!(findings[0]["kind"], "vanishedBurst");
    assert_eq!(findings[0]["severity"], "warning", "never critical: another device does the same");
}

/// Ordinary words that happen to read as a bank account number are none: « at 12 in room 15 to
/// go over » passes Austria's length and check digits. A known supplier writing about a meeting
/// is no alarm.
#[test]
fn ordinary_words_are_no_bank_account_number() {
    let (mut s, account) = session_with_account("fraud-iban-words");
    let key = quatrelle_model::MessageKey { account: account.clone(), folder: "INBOX".into(), validity: 1, uid: 1 };
    s.apply(body(&key, "billing@supplier.example", &format!("Payez sur {IBAN_1}")));
    s.apply(body(
        &key,
        "billing@supplier.example",
        "Hello Sam we can meet on 1 March at 12 in room 15 to go over the open orders and the budget for next year",
    ));
    s.apply(body(
        &key,
        "billing@supplier.example",
        "Hello Sam we can meet on 2 March at 15 in room 11 to go over the open orders and the budget for next year",
    ));
    assert!(fraud_notices(&s).is_empty(), "{:?}", fraud_notices(&s));
}

/// A supplier's first message giving two banks (or its number twice, in the text and the
/// signature) is the baseline, not a change of bank details.
#[test]
fn a_first_message_with_two_numbers_is_the_baseline() {
    let (mut s, account) = session_with_account("fraud-iban-two");
    let key = quatrelle_model::MessageKey { account: account.clone(), folder: "INBOX".into(), validity: 1, uid: 1 };
    s.apply(body(&key, "billing@supplier.example", &format!("Nouveau RIB pour nos clients. Banque A : {IBAN_1}\nBanque B : {IBAN_2}")));
    assert!(fraud_notices(&s).is_empty(), "{:?}", fraud_notices(&s));
}

/// The user's own mail is no correspondent's: what they send (the bank details they pass on,
/// their company's new RIB) is never « a new bank account number from someone ».
#[test]
fn the_users_own_mail_is_no_correspondents() {
    let (mut s, account) = session_with_account("fraud-iban-own");
    with_sent(&mut s, &account);
    let sent_key = |uid: u32| quatrelle_model::MessageKey { account: account.clone(), folder: "Sent Items".into(), validity: 1, uid };
    s.apply(body(&sent_key(1), "zoe@contoso.example", &format!("Notre RIB : {IBAN_1}")));
    s.apply(body(&sent_key(2), "zoe@contoso.example", &format!("Changement de coordonnées bancaires : notre nouveau RIB {IBAN_2}")));
    // Copied to herself, in the Inbox.
    let inbox = quatrelle_model::MessageKey { account: account.clone(), folder: "INBOX".into(), validity: 1, uid: 3 };
    s.apply(body(&inbox, "Zoe@Contoso.example", "Nouveau RIB : DE89370400440532013000"));
    assert!(fraud_notices(&s).is_empty(), "{:?}", fraud_notices(&s));
}

/// The numbers seen are kept on the disk: after a restart, a known supplier's new number is still
/// news (not the baseline of a correspondent met anew).
#[test]
fn the_numbers_seen_survive_a_reopen() {
    let store = temp("fraud-iban-reopen");
    let mut s = Session::open(Some(store.clone()), quatrelle_model::dates::Clock::new(NOW, 0));
    let account = s
        .run("account.add", &json!({"email": "zoe@contoso.example", "password": "pw", "ews": "https://mail.contoso.example/EWS/Exchange.asmx"}))
        .unwrap()["account"]
        .as_str()
        .unwrap()
        .to_string();
    s.take_jobs();
    let key = quatrelle_model::MessageKey { account: account.clone(), folder: "INBOX".into(), validity: 1, uid: 1 };
    s.apply(body(&key, "billing@supplier.example", &format!("Payez sur {IBAN_1}")));
    drop(s);
    let mut s = Session::open(Some(Store::open(store.root()).unwrap()), quatrelle_model::dates::Clock::new(NOW + 1, 0));
    s.apply(body(&key, "billing@supplier.example", &format!("Payez sur {IBAN_2}")));
    assert_eq!(fraud_notices(&s).len(), 1, "a new number of a supplier known before the restart: {:?}", fraud_notices(&s));
}

/// A message of `from` kept in the cache as a sync keeps it (downloaded ahead, never opened), and
/// its line in the folder's list: it came to the server at `came`.
fn kept(store: &Store, account: &str, folder: &str, uid: u32, came: i64, from: &str, text: &str) -> Summary {
    let key = quatrelle_model::MessageKey { account: account.into(), folder: folder.into(), validity: 1, uid };
    let raw =
        format!("From: {from}\r\nTo: zoe@contoso.example\r\nSubject: Coordonnées\r\nMessage-ID: <kept{uid}@supplier.example>\r\n\r\n{text}\r\n");
    store.write_body(&key, raw.as_bytes()).unwrap();
    Summary { key, subject: "Coordonnées".into(), date: came, received: came, ..Default::default() }
}

const CHANGE: &str = "Suite à un changement de coordonnées bancaires, merci de prendre en compte ce nouveau RIB : GB82 WEST 1234 5698 7654 32";

/// What a sync keeps in the cache is read by the fraud watch without being opened (Exchange's
/// Cached Exchange Mode downloads new mail ahead, as IMAP, JMAP and Graph do): a known supplier's
/// second message asking to pay a new number is said, once — opening it, or a restart, doesn't
/// read it again.
#[test]
fn mail_a_sync_keeps_ahead_is_read_by_the_watch_once() {
    let (mut s, account) = session_with_account("fraud-iban-ahead");
    with_sent(&mut s, &account);
    let store = s.store.clone().unwrap();
    let first = kept(&store, &account, "INBOX", 1, NOW - 3600, "billing@supplier.example", "Nos coordonnées : DE89 3704 0044 0532 0130 00");
    synced(&mut s, &account, "INBOX", vec![first], vec![]);
    assert!(fraud_notices(&s).is_empty(), "the first number is the baseline: {:?}", fraud_notices(&s));
    let second = kept(&store, &account, "INBOX", 2, NOW - 60, "billing@supplier.example", CHANGE);
    synced(&mut s, &account, "INBOX", vec![second.clone()], vec![]);
    let n = fraud_notices(&s);
    assert_eq!(n.len(), 1, "{n:?}");
    assert!(n[0].contains("asks for a change of bank details"), "{n:?}");
    // Opened: its source comes from the cache, and isn't read again.
    s.apply(Event::Body { key: second.key.clone(), raw: store.read_body(&second.key).unwrap() });
    let report = s.run("security.fraud.report", &json!({"account": account})).unwrap();
    assert_eq!(report["findings"].as_array().unwrap().len(), 1, "{report}");
    // After a restart: the report is read from the disk, nothing is read again at the start.
    drop(s);
    let mut s = Session::open(Some(Store::open(store.root()).unwrap()), quatrelle_model::dates::Clock::new(NOW + 5, 0));
    let report = s.run("security.fraud.report", &json!({"account": account})).unwrap();
    assert_eq!(report["findings"].as_array().unwrap().len(), 1, "kept across a restart: {report}");
    assert_eq!(report["correspondents"], 1, "{report}");
    s.apply(Event::Status { account: account.clone(), status: SyncStatus::Online { at: NOW + 5 } });
    assert!(fraud_notices(&s).is_empty(), "nothing read again at the start: {:?}", fraud_notices(&s));
}

/// Mail kept together (a first sync, newest first) is weighed in the order it came to the server;
/// mail older than a month (Download all, an account's first sync) isn't read, nor the user's own
/// (Sent Items).
#[test]
fn mail_kept_together_is_weighed_in_the_order_it_came() {
    let (mut s, account) = session_with_account("fraud-iban-together");
    with_sent(&mut s, &account);
    let store = s.store.clone().unwrap();
    let newer = kept(&store, &account, "INBOX", 3, NOW - 60, "billing@supplier.example", CHANGE);
    let older = kept(&store, &account, "INBOX", 2, NOW - 3600, "billing@supplier.example", "Nos coordonnées : DE89 3704 0044 0532 0130 00");
    let old = kept(&store, &account, "INBOX", 1, NOW - 40 * 86_400, "old@supplier.example", "RIB : FR76 3000 6000 0112 3456 7890 189");
    let sent = kept(&store, &account, "Sent Items", 1, NOW - 60, "other@contoso.example", "RIB : FR14 2004 1010 0505 0001 3M02 606");
    let list = quatrelle_store::FolderState { validity: 1, uid_next: 4, messages: vec![newer, older, old], ..Default::default() };
    store.save_folder(&account, "INBOX", &list).unwrap();
    store
        .save_folder(&account, "Sent Items", &quatrelle_store::FolderState { validity: 1, uid_next: 2, messages: vec![sent], ..Default::default() })
        .unwrap();
    s.apply(Event::FolderChanged { account: account.clone(), folder: "INBOX".into() });
    let n = fraud_notices(&s);
    assert_eq!(n.len(), 1, "{n:?}");
    assert!(n[0].contains("asks for a change of bank details"), "the newer message is the change: {n:?}");
    let report = s.run("security.fraud.report", &json!({"account": account})).unwrap();
    assert_eq!(report["correspondents"], 1, "old mail and the user's own aren't read: {report}");
}

/// Where the window has a lane for it, the reading is the lane's (nothing parsed on the window's
/// thread), one piece of work out at a time, and what it read is weighed at the next look.
#[test]
fn the_window_reads_on_its_lane() {
    let (mut s, account) = session_with_account("fraud-iban-lane");
    with_sent(&mut s, &account);
    s.defer_fraud_reading(true);
    let store = s.store.clone().unwrap();
    let first = kept(&store, &account, "INBOX", 1, NOW - 3600, "billing@supplier.example", "Nos coordonnées : DE89 3704 0044 0532 0130 00");
    let second = kept(&store, &account, "INBOX", 2, NOW - 60, "billing@supplier.example", CHANGE);
    synced(&mut s, &account, "INBOX", vec![first, second], vec![]);
    assert!(fraud_notices(&s).is_empty(), "nothing read on the window's thread");
    let work = s.take_fraud_work().expect("work for the lane");
    assert!(s.take_fraud_work().is_none(), "one out at a time");
    work.run();
    assert!(s.take_fraud_work().is_none(), "nothing left to read");
    let n = fraud_notices(&s);
    assert_eq!(n.len(), 1, "{n:?}");
    assert!(n[0].contains("asks for a change of bank details"), "{n:?}");
}

/// A fraud finding accepted away (« This is me ») that comes back later is said again: here sent
/// mail vanishing in a burst, the same count again an hour and more after the acceptance. What
/// had been said was kept in memory after it, and the second burst was on the banner only.
#[test]
fn a_fraud_finding_that_comes_back_after_this_is_me_is_said_again() {
    let (mut s, account) = session_with_account("fraud-comes-back");
    with_sent(&mut s, &account);
    let burst = |s: &mut Session, from: u32| {
        let now = s.clock.now;
        synced(s, &account, "Sent Items", (from..from + 6).map(|u| sent(&account, u, now - 600)).collect(), vec![]);
        for u in from..from + 6 {
            synced(s, &account, "Sent Items", vec![], vec![u]);
        }
    };
    burst(&mut s, 20);
    assert_eq!(fraud_notices(&s).len(), 1, "the burst is said");
    s.run("security.rules.accept", &json!({"account": account})).unwrap();
    s.clock.now += 3 * 3600;
    burst(&mut s, 40);
    let report = s.run("security.fraud.report", &json!({"account": account})).unwrap();
    assert_eq!(report["findings"].as_array().map_or(0, Vec::len), 1, "found again: {report}");
    assert_eq!(fraud_notices(&s).len(), 2, "and said again: {:?}", fraud_notices(&s));
}
