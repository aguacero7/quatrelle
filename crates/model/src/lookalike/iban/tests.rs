// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin

use super::*;

/// A real, check-valid IBAN (mod 97 = 1).
const FR_IBAN: &str = "FR7630006000011234567890189";
const FR_IBAN_2: &str = "FR1420041010050500013M02606";
const DE_IBAN: &str = "DE89370400440532013000";

#[test]
fn a_valid_iban_passes_and_a_tampered_one_fails() {
    assert!(valid(FR_IBAN));
    assert!(valid(DE_IBAN));
    assert!(mod97(FR_IBAN));
    // One digit changed: the check digits no longer add up.
    assert!(!valid("FR7630006000011234567890188"));
    // Wrong length for France (27): refused even with a passing mod 97.
    assert!(!valid("FR76300060000112345678901"));
    // Too short, or not starting with two letters and two digits.
    assert!(!valid("FR76"));
    assert!(!valid("1R7630006000011234567890189"));
    assert!(!valid("FRXX30006000011234567890189"));
}

#[test]
fn extraction_reads_ibans_with_spaces_and_a_label_and_caps_them() {
    let text = format!(
        "Bonjour,\nveuillez virer sur le IBAN: {} 3000 6000 0112 3456 7890 189 merci.\nAutre: {}.",
        &FR_IBAN[..4], FR_IBAN_2
    );
    let found = extract(&text);
    assert!(found.contains(&FR_IBAN.to_string()), "spaced IBAN found: {found:?}");
    assert!(found.contains(&FR_IBAN_2.to_string()), "labelled IBAN found: {found:?}");
    // Lower-case and noisy text still reads.
    assert!(extract(&format!("iban {} ", DE_IBAN.to_lowercase())).contains(&DE_IBAN.to_string()));
    // A long run of letters and spaces is cut, not read as one huge candidate.
    let noise = "a b c d e f g h i j k l m n o p q r s t u v w x y z aa bb cc dd ee ff gg hh ii jj kk ll mm nn oo pp qq rr ss tt uu vv ww xx yy zz 11 22 33 44";
    assert!(extract(noise).is_empty());
    // Capped.
    let many = (0..40).map(|i| format!("FR76 3000 6000 0112 3456 789{:03}", i)).collect::<Vec<_>>().join(" ");
    assert!(extract(&many).len() <= MAX_IBANS_PER_MESSAGE);
}

#[test]
fn change_phrases_are_recognized_in_french_and_english_accents_included() {
    assert!(asks_change("Merci de prendre en compte notre NOUVEAU RIB."));
    assert!(asks_change("Suite à un changement de coordonnées bancaires, voici le nouvel IBAN."));
    assert!(asks_change("Please use these new bank details for the payment."));
    assert!(asks_change("Our bank account has changed, wire to the new account."));
    assert!(!asks_change("Voici le relevé du mois, merci."));
    assert!(!asks_change("The meeting is moved to Tuesday."));
}

#[test]
fn a_new_iban_for_a_known_correspondent_is_a_finding_the_first_one_is_not() {
    let mut doc = FraudDoc::new(42);
    // First message from the supplier: its IBAN becomes the baseline, no finding.
    let f = audit_incoming(&mut doc, 1000, "billing@supplier.example", &format!("Payez sur {}", FR_IBAN));
    assert!(f.is_empty());
    assert_eq!(doc.correspondents["billing@supplier.example"].last4, "0189");
    // Same IBAN again: nothing.
    let f = audit_incoming(&mut doc, 2000, "billing@supplier.example", &format!("Rappel: {}", FR_IBAN));
    assert!(f.is_empty());
    // A different IBAN from the same address: a warning; with the change phrase, critical.
    let f = audit_incoming(&mut doc, 3000, "billing@supplier.example", &format!("Nouveau RIB: {}", FR_IBAN_2));
    assert_eq!(f.len(), 1);
    assert!(matches!(&f[0], FraudFinding::NewBankDetails { asked: true, last4, .. } if last4 == "2606"));
    assert_eq!(f[0].severity(), Severity::Critical);
    // And it's kept as the new one: repeating it says nothing more.
    let f = audit_incoming(&mut doc, 4000, "billing@supplier.example", &format!("Nouveau RIB: {}", FR_IBAN_2));
    assert!(f.is_empty());
    // Another correspondent is independent.
    let f = audit_incoming(&mut doc, 5000, "other@supplier.example", &format!("{}", FR_IBAN));
    assert!(f.is_empty(), "a new correspondent's first IBAN is its baseline");
    // The full IBAN is nowhere in the document.
    let json = serde_json::to_string(&doc).unwrap();
    assert!(!json.contains(FR_IBAN) && !json.contains(FR_IBAN_2));
}

#[test]
fn an_outgoing_iban_never_sent_is_a_warning_then_quiet() {
    let mut doc = FraudDoc::new(7);
    let f = audit_outgoing(&mut doc, &format!("Please pay on {}", DE_IBAN));
    assert_eq!(f.len(), 1);
    assert!(matches!(&f[0], FraudFinding::UnknownOutgoing { last4 } if last4 == "3000"));
    assert_eq!(f[0].severity(), Severity::Warning);
    let f = audit_outgoing(&mut doc, &format!("Again {}", DE_IBAN));
    assert!(f.is_empty());
}

#[test]
fn vanished_messages_are_counted_and_a_sent_burst_is_critical() {
    let mut doc = FraudDoc::new(1);
    let mut local = std::collections::HashSet::new();
    local.insert(7u32);
    // One removed locally: nothing. Two removed by the server: a finding.
    let f = audit_vanished(&mut doc, 1000, "INBOX", false, &[7, 8, 9], &local);
    assert_eq!(f.len(), 1);
    assert!(matches!(&f[0], FraudFinding::Vanished { folder, count: 2 } if folder == "INBOX"));
    assert_eq!(f[0].severity(), Severity::Warning);
    // A burst in Sent Items: five vanishings in the hour make it critical.
    let mut f = Vec::new();
    for i in 0..5u32 {
        f = audit_vanished(&mut doc, 1000 + i64::from(i), "Sent Items", true, &[100 + i], &local);
    }
    assert!(f.iter().any(|x| matches!(x, FraudFinding::VanishedBurst { count, .. } if *count >= BURST_COUNT)));
    // Old records leave the window.
    let f = audit_vanished(&mut doc, 1000 + BURST_WINDOW_SECS + 10, "Sent Items", true, &[200], &local);
    assert!(f.iter().all(|x| !matches!(x, FraudFinding::VanishedBurst { .. })));
}

#[test]
fn the_document_round_trips() {
    let mut doc = FraudDoc::new(99);
    audit_incoming(&mut doc, 1, "a@b.example", FR_IBAN);
    audit_outgoing(&mut doc, DE_IBAN);
    audit_vanished(&mut doc, 2, "INBOX", false, &[3], &std::collections::HashSet::new());
    let json = serde_json::to_string(&doc).unwrap();
    assert_eq!(serde_json::from_str::<FraudDoc>(&json).unwrap(), doc);
}
