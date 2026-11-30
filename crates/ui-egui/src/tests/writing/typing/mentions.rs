// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! UI tests: `@` in the subject, as Outlook has it. `@` and a letter open, under the subject, the
//! people the To field offers; Enter takes the one lit, who goes in To, and the subject has
//! `@Name` in plain text; Escape closes the list and leaves the subject and its keyboard alone.

use super::*;
use crate::reading::subject_id;
use crate::rich_edit::Mentions;

/// A frame with `events`, then a few for what they started.
fn settle(ctx: &egui::Context, a: &mut MailApp, events: Vec<Event>) {
    frame(ctx, a, events);
    for _ in 0..3 {
        frame(ctx, a, vec![]);
    }
}

/// The subject's mention list, as kept between frames.
fn list(ctx: &egui::Context, subject: egui::Id) -> Mentions {
    ctx.data_mut(|d| d.get_temp::<Mentions>(subject.with("mentions"))).unwrap_or_default()
}

#[test]
fn at_in_the_subject_offers_the_people_and_takes_one() {
    let (mut a, dir) = app("subject-mention");
    a.session.prefs.new_mail_window = false;
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"subject": "Revue pour "}));
    frame(&ctx, &mut a, vec![]);
    let sid = subject_id(a.session.compose.as_ref().unwrap().id);
    ctx.memory_mut(|m| m.request_focus(sid));
    crate::rich_edit::set_caret(&ctx, sid, 11, 11);
    settle(&ctx, &mut a, vec![]);
    // `@` alone opens nothing; a letter after it does.
    settle(&ctx, &mut a, vec![Event::Text("@".into())]);
    assert!(!list(&ctx, sid).showing(), "a bare @ opens nothing");
    settle(&ctx, &mut a, vec![Event::Text("zo".into())]);
    let m = list(&ctx, sid);
    assert!(m.showing(), "@zo opens the list");
    let names: Vec<String> = m.open.as_ref().map(|o| o.list.iter().map(|s| s.who.display().to_string()).collect()).unwrap_or_default();
    assert!(names.iter().any(|n| n == "Zoe Park"), "{names:?}");
    let row = names.iter().position(|n| n == "Zoe Park").unwrap_or(0);
    for _ in 0..row {
        settle(&ctx, &mut a, vec![key(Key::ArrowDown, Modifiers::NONE)]);
    }
    settle(&ctx, &mut a, vec![key(Key::Enter, Modifiers::NONE)]);
    let c = a.session.compose.as_ref().unwrap();
    assert_eq!(c.subject, "Revue pour @Zoe Park", "plain text in the subject");
    assert!(c.to.contains("zoe@studio.example"), "to: {}", c.to);
    assert!(!list(&ctx, sid).showing(), "the list closed");
    assert!(ctx.memory(|m| m.has_focus(sid)), "the keyboard stays in the subject");
    assert_eq!(crate::rich_edit::caret(&ctx, sid), Some((20, 20)), "the cursor after the mention");
    // Escape closes the list, the subject as typed and its keyboard kept; To isn't touched.
    settle(&ctx, &mut a, vec![Event::Text(" @zo".into())]);
    assert!(list(&ctx, sid).showing());
    settle(&ctx, &mut a, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(!list(&ctx, sid).showing(), "Escape closed it");
    let c = a.session.compose.as_ref().unwrap();
    assert_eq!(c.subject, "Revue pour @Zoe Park @zo");
    assert_eq!(c.to.matches("zoe@studio.example").count(), 1, "to: {}", c.to);
    assert!(ctx.memory(|m| m.has_focus(sid)), "Escape left the keyboard in the subject");
    let _ = std::fs::remove_dir_all(dir);
}
