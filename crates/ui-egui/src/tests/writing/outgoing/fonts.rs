// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! UI tests: the size new messages are written in (issue #267) — the editor draws the text in
//! it, the size box shows it, and a size set on text keeps its own.

use super::*;

/// The size for new messages is the message's own: text with no size of its own is drawn in it,
/// a size set on text keeps its own, and setting the message's own size again takes it off.
#[test]
fn the_size_for_new_messages_is_written_in() {
    let (mut a, _) = app("sizes-new-messages");
    a.session.prefs.new_mail_window = false;
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    a.run("options.composeSize", json!({"size": 14}));
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "ann@x.example", "subject": "Plan", "body": "Hello there"}));
    frame(&ctx, &mut a, vec![]);
    let mut c = a.session.compose.clone().expect("a message is written");
    assert_eq!(c.size, Some(14));
    assert_eq!(c.base_size(), 14);
    // A size set on text keeps its own: 11 is a size of its own in a 14-point message, and 14
    // is none of the text's.
    let mut ed = crate::rich_edit::Editor::new(c.id);
    ed.sel = 0..5;
    crate::rich_edit::apply(&mut ed, &mut c, crate::rich_edit::Op::Size(11));
    assert_eq!(c.styles.style(0).size, Some(11));
    let html = c.bodies().1.unwrap_or_default();
    assert!(html.contains("font-size: 14pt") && html.contains("<span style=\"font-size:11pt\">Hello</span>"), "{html}");
    crate::rich_edit::apply(&mut ed, &mut c, crate::rich_edit::Op::Size(14));
    assert_eq!(c.styles.style(0).size, None, "the message's own size set on text is none of its own");
    // Bigger and smaller step from the message's own size.
    crate::rich_edit::apply(&mut ed, &mut c, crate::rich_edit::Op::Grow);
    assert_eq!(c.styles.style(0).size, Some(16));
}
