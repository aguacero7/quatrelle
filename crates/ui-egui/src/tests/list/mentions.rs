// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! UI tests: a received message that mentions the account (`@…` to its own address) is marked
//! in the list once its source came — the row says « Mentioned » aloud, the Mentioned filter
//! tab is beside the others and keeps exactly those messages; the reading pane lights the
//! mention of the reader, not those of others.

use super::follow_up::{Textures, frame_kept};
use super::*;

/// An HTML message in the sample Inbox that mentions the account's own address, its source
/// delivered; its key.
fn mentioned_inbox(a: &mut MailApp, name: &str, subject: &str, html: &str) -> MessageKey {
    let store = a.session.store.clone().unwrap();
    let raw = format!(
        "From: Zoe Park <zoe@studio.example>\r\nTo: Riley Moreno <riley@studio.example>\r\nSubject: {subject}\r\n\
         Date: Wed, 22 Oct 2026 10:00:00 +0200\r\nMessage-ID: <ui-{name}@studio.example>\r\nMIME-Version: 1.0\r\n\
         Content-Type: text/html; charset=utf-8\r\n\r\n{html}"
    );
    let mut fs = store.load_folder("sample", "INBOX").unwrap();
    let uid = fs.uid_next.max(1);
    let key = MessageKey { account: "sample".into(), folder: "INBOX".into(), validity: fs.validity.max(1), uid };
    store.write_body(&key, raw.as_bytes()).unwrap();
    fs.messages.push(quatrelle_engine::mime::summary_from_full(raw.as_bytes(), key.clone(), Default::default(), raw.len() as u32, NOW));
    fs.uid_next = uid + 1;
    store.save_folder("sample", "INBOX", &fs).unwrap();
    a.session.apply(MailEvent::FolderChanged { account: "sample".into(), folder: "INBOX".into() });
    let raw = store.read_body(&key).unwrap();
    a.session.apply(MailEvent::Body { key: key.clone(), raw });
    key
}

/// The list shows the mention, says it aloud, and the filter keeps it alone.
#[test]
fn a_mentioned_message_is_marked_said_and_filtered() {
    let (mut a, dir) = app("list-mentions");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut tex = Textures::default();
    frame_kept(&ctx, &mut a, &mut tex, None);
    a.run("folder.open", json!({"account": "sample", "folder": "INBOX"}));
    let key = mentioned_inbox(&mut a, "mention-ui", "Rentrée 2026", r#"<p>Salut <a href="mailto:riley@studio.example">@Riley</a>, à jeudi !</p>"#);
    // An ordinary message beside it.
    mentioned_inbox(&mut a, "plain-ui", "Ordinaire", "<p>Salut Riley, à jeudi !</p>");
    assert!(a.session.summary(&key).is_some_and(|m| m.mentioned), "the mention is marked");
    let plain = a.session.list.iter().find(|m| m.subject == "Ordinaire").map(|m| m.key.clone()).unwrap();
    assert!(a.session.summary(&plain).is_some_and(|m| !m.mentioned));
    let shown = frame_kept(&ctx, &mut a, &mut tex, None);
    // The row of the mentioned message says it, after who, subject and when.
    let row = shown.iter().find(|l| l.contains("Rentrée 2026")).cloned().unwrap_or_default();
    assert!(row.contains("Mentioned"), "{row:?}");
    let plain_row = shown.iter().find(|l| l.contains("Ordinaire")).cloned().unwrap_or_default();
    assert!(!plain_row.contains("Mentioned"), "{plain_row:?}");
    // The Mentioned tab is beside All, Unread, Flagged and Has files.
    for tab in ["All", "Unread", "Flagged", "Mentioned", "Has files"] {
        assert!(shown.iter().any(|l| l == tab), "{tab} in {shown:?}");
    }
    // The filter keeps exactly the mentioned one.
    a.run("list.filter", json!({"value": "mentioned"}));
    let out = a.session.run("list.messages", &json!({})).unwrap();
    let subjects: Vec<&str> = out["messages"].as_array().unwrap().iter().filter_map(|m| m["subject"].as_str()).collect();
    assert_eq!(subjects, ["Rentrée 2026"], "{subjects:?}");
    let _ = std::fs::remove_dir_all(dir);
}

/// A mention of `addr`, as Outlook writes one.
fn outlook_mention(addr: &str, name: &str) -> String {
    format!(
        "<a id=\"OWAAM556BB82FE06D407F83EF8A9FF198E830\" href=\"mailto:{addr}\">\
         <span style=\"font-family:&quot;Aptos&quot;,sans-serif;text-decoration:none\">@{name}</span></a>"
    )
}

/// The look of the text `text` as last drawn: the first piece of text that is it (the list's
/// preview of the message holds it in a sentence).
fn drawn(shapes: &[egui::Shape], text: &str) -> Option<egui::text::TextFormat> {
    shapes.iter().find_map(|s| {
        let egui::Shape::Text(t) = s else { return None };
        t.galley.job.sections.iter().find_map(|sec| {
            let (start, end): (usize, usize) = (sec.byte_range.start.into(), sec.byte_range.end.into());
            t.galley.job.text.get(start..end).filter(|x| x.trim() == text).map(|_| sec.format.clone())
        })
    })
}

/// The reading pane lights the mention of the reader as Outlook does (in bold, on the
/// selection's colour); the mention of someone else stays a link.
#[test]
fn the_reading_pane_lights_a_mention_of_the_reader_alone() {
    let (mut a, dir) = app("reading-mentions");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    a.run("folder.open", json!({"account": "sample", "folder": "INBOX"}));
    let html = format!(
        "<p>Bonjour {} et {}, à jeudi.</p>",
        outlook_mention("riley@studio.example", "Riley Moreno"),
        outlook_mention("zoe@studio.example", "Zoe Park")
    );
    let key = mentioned_inbox(&mut a, "reading-mention", "Relecture", &html);
    a.run("list.open", json!({"key": key.to_id()}));
    for _ in 0..12 {
        frame(&ctx, &mut a, vec![]);
    }
    let shapes = frame_shapes(&ctx, &mut a, vec![], egui::vec2(1280.0, 800.0));
    let mine = drawn(&shapes, "@Riley Moreno").expect("the mention of me is drawn");
    let theirs = drawn(&shapes, "@Zoe Park").expect("the mention of Zoe is drawn");
    let t = a.ui.tokens;
    assert_eq!(mine.background, t.accent_soft, "mine is lit");
    assert_eq!(mine.color, t.accent);
    assert_eq!(theirs.background, egui::Color32::TRANSPARENT, "someone else's isn't");
    assert_eq!(theirs.color, t.accent, "it's a link");
    assert_ne!(mine.font_id, theirs.font_id, "mine is in bold");
    assert_eq!(mine.font_id.size, theirs.font_id.size);
    let _ = std::fs::remove_dir_all(dir);
}
