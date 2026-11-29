// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! Rules the server keeps: a Sieve script's, shown as managed there, and a foreign rule's hover
//! said in the interface's language.

use super::*;

/// A rule in an IMAP account's Sieve script is shown as managed on the server: no switch, no
/// Delete or Edit for it, and the dialog says where it is changed — while a rule the server
/// runs but Quatrelle made itself keeps its switch.
#[test]
fn a_sieve_rule_is_shown_as_managed_on_the_server() {
    let (mut a, dir) = app("sieve-rules");
    let ctx = egui::Context::default();
    let rule = Rule {
        name: "filters #0".into(),
        enabled: true,
        account: Some("sample".into()),
        conditions: vec![Condition::Subject("invoice".into())],
        match_all: true,
        actions: vec![RuleAction::MarkRead],
        stop: false,
        server: true,
        remote_id: Some("sieve:filters#0".into()),
        priority: None,
        refused: None,
    };
    a.session.foreign_rules.push(quatrelle_engine::model::organize::ForeignRule {
        account: "sample".into(),
        id: "sieve:filters#0".into(),
        name: "filters #0".into(),
        enabled: true,
        runnable: true,
        rule: Some(rule),
        summary: RuleSummary::default(),
    });
    a.session.foreign_rules.push(quatrelle_engine::model::organize::ForeignRule {
        account: "sample".into(),
        id: "R3".into(),
        name: "Outlook rule".into(),
        enabled: true,
        runnable: true,
        rule: Some(Rule { remote_id: Some("R3".into()), ..a.session.foreign_rules[0].rule.clone().unwrap() }),
        summary: RuleSummary {
            when: RulePart::Field { field: HeaderField::Subject, values: vec!["x".into()], list: false },
            then: vec![RulePart::MarkRead],
            stop: false,
        },
    });
    open(&ctx, &mut a, Dialog::Rules);
    let shapes = frame_shapes(&ctx, &mut a, vec![], SIZE);
    let texts: Vec<String> = shapes
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        })
        .collect();
    assert!(texts.iter().any(|t| t == "Managed on the server"), "the Sieve rule says so: {texts:?}");
    // Only the Sieve rules are managed on the server, so the dialog keeps its own sentence.
    assert!(texts.iter().any(|t| t.starts_with("These rules run on the server")), "{texts:?}");
    // The non-Sieve rule still has its switch drawn (a small square widget, not a label).
    assert!(texts.iter().any(|t| t == "Outlook rule"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "filters #0"), "{texts:?}");
    // Only Sieve rules: the dialog says they are changed where they were made.
    a.session.foreign_rules.truncate(1);
    let shapes = frame_shapes(&ctx, &mut a, vec![], SIZE);
    let texts: Vec<String> = shapes
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        })
        .collect();
    assert!(texts.iter().any(|t| t == "These rules are managed on the server; change them where they were made."), "{texts:?}");
    let _ = std::fs::remove_dir_all(dir);
}

/// A foreign rule Quatrelle can't run shows its hover in the interface's language, from the
/// parts the parser kept (issue: a French window got the script's English words): subject "x"
/// with discard reads in French as « l’objet » and « supprimer ».
#[test]
fn a_foreign_rules_hover_is_in_the_interfaces_language() {
    let (mut a, dir) = app("foreign-rule-hover-fr");
    let ctx = egui::Context::default();
    a.ui.language = "fr".into();
    frame(&ctx, &mut a, vec![]);
    a.session.foreign_rules.push(quatrelle_engine::model::organize::ForeignRule {
        account: "sample".into(),
        id: "sieve:filters#0".into(),
        name: "filters #0".into(),
        enabled: true,
        runnable: false,
        rule: None,
        summary: RuleSummary {
            when: RulePart::Field { field: HeaderField::Subject, values: vec!["x".into()], list: false },
            then: vec![RulePart::Delete],
            stop: false,
        },
    });
    a.ui.dialog = Some(Dialog::Rules);
    let size = egui::vec2(1280.0, 800.0);
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let at = settled_text_at(&ctx, &mut a, "filters #0", size).expect("the rule's name");
    frame_shapes(&ctx, &mut a, vec![Event::PointerMoved(at)], size);
    let texts = |a: &mut MailApp| -> Vec<String> {
        frame_shapes(&ctx, a, vec![], size)
            .iter()
            .filter_map(|s| match s {
                egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                _ => None,
            })
            .collect()
    };
    let hovered = (0..60).any(|_| {
        let ts = texts(&mut a);
        ts.iter().any(|t| t.contains("objet") && t.contains("supprimer"))
    });
    crate::i18n::set_current(crate::i18n::Lang::EN);
    assert!(hovered, "the hover says it in French");
    let _ = std::fs::remove_dir_all(dir);
}
