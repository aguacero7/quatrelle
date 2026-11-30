// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! UI tests: pictures in a line of text drawn as a browser draws them: at the size their tag
//! sets, round when it says so, with the room it leaves around them, beside their words and lined
//! up with them as the message says.

use super::*;
use egui::{Rect, Shape};

/// A notification as a code forge sends one, written here: an avatar 20 by 20, round, beside the
/// words in a flexbox row lining them up in the middle (its address with `&amp;`, as the forge
/// writes it); a badge in a line of text, on its baseline; a counter's pixel at the end.
const NOTIFICATION: &str = r#"<div style="display: flex; flex-wrap: wrap; white-space: pre-wrap; align-items: center; "><img height="20" width="20" style="border-radius:50%; margin-right: 4px;" decoding="async" src="https://avatars.forge.example/u/4821?s=20&amp;v=4" /><strong>sam-k</strong> opened an issue <a href="https://forge.example/studio/app/issues/7">(studio/app#7)</a></div>
<p dir="auto">The search box forgets the last query.</p>
<p>Checks: <img src="https://forge.example/badge.png" width="48" height="48" alt="passing"> all green</p>
<p style="font-size:small;color:#666;">&mdash;<br />Reply to this email directly.<img src="https://forge.example/notifications/beacon/AB12.gif" height="1" width="1" alt="" /></p>"#;

/// The avatar's address as a browser reads it.
const AVATAR: &str = "https://avatars.forge.example/u/4821?s=20&v=4";

/// The picture drawn `w` by `h` points (±1).
fn drawn(shapes: &[Shape], w: f32, h: f32) -> Option<egui::epaint::RectShape> {
    shapes.iter().find_map(|s| match s {
        Shape::Rect(r) if r.brush.is_some() && (r.rect.width() - w).abs() < 1.0 && (r.rect.height() - h).abs() < 1.0 => Some(r.clone()),
        _ => None,
    })
}

/// Where the words of the text drawn that holds `words` are: from their first letter to their
/// end, as tall as their font (not their row, which a picture beside makes taller).
fn words(shapes: &[Shape], words: &str) -> Option<Rect> {
    shapes.iter().rev().find_map(|s| match s {
        Shape::Text(t) if t.galley.text().contains(words) => {
            let row = t.galley.rows.first()?;
            let g = row.glyphs.first()?;
            let top = t.pos.y + row.pos.y + g.pos.y - g.font_ascent;
            let line = row.rect_without_leading_space().translate(t.pos.to_vec2());
            Some(Rect::from_min_max(egui::pos2(line.left(), top), egui::pos2(line.right(), top + g.font_height)))
        }
        _ => None,
    })
}

/// The forge's notification, its pictures shown and the avatar served bigger than it says (420
/// pixels, as a forge serves its default avatars): the avatar at the 20 by 20 its tag sets (it
/// was drawn at its own 420), round, its words on its line in the middle of it, 4 points after
/// it; the badge on the baseline of its words; the pixel never asked for.
#[test]
fn a_forges_avatar_sits_round_and_small_beside_its_words() {
    use super::super::list::follow_up::{Textures, frame_with_size};
    let (mut a, dir) = app_with_html("forge-avatar", "[studio/app] Search forgets (Issue #7)", NOTIFICATION);
    let ctx = egui::Context::default();
    // Its textures kept, to paint it when asked (`QUATRELLE_FRAME_PNG`, a folder).
    let mut tex = Textures::default();
    let size = (1280, 800);
    frame_with_size(&ctx, &mut a, &mut tex, vec![], None, size);
    let k = a.session.list.iter().find(|m| m.subject.contains("Search forgets")).map(|m| m.key.clone()).unwrap();
    a.run("list.open", json!({"key": k.to_id()}));
    a.session.take_jobs();
    a.run("message.showPictures", json!({}));
    let asked: Vec<String> = a
        .session
        .take_jobs()
        .into_iter()
        .filter_map(|j| if let quatrelle_engine::model::Job::FetchUrl { url } = j { Some(url) } else { None })
        .collect();
    assert_eq!(asked, [AVATAR, "https://forge.example/badge.png"], "the pixel is never asked for");
    a.session.apply(MailEvent::Fetched { url: AVATAR.into(), data: Some(png(420, 420)), error: None });
    a.session.apply(MailEvent::Fetched { url: "https://forge.example/badge.png".into(), data: Some(png(96, 96)), error: None });
    for _ in 0..3 {
        frame_with_size(&ctx, &mut a, &mut tex, vec![], None, size);
    }
    let png_at = std::env::var_os("QUATRELLE_FRAME_PNG").map(|d| std::path::PathBuf::from(d).join("forge-avatar.png"));
    let shapes = frame_with_size(&ctx, &mut a, &mut tex, vec![], png_at, size).1;
    let avatar = drawn(&shapes, 20.0, 20.0).expect("the avatar at the 20 by 20 its tag sets");
    assert!(drawn(&shapes, 420.0, 420.0).is_none(), "not at its own size");
    assert_eq!(avatar.corner_radius, egui::CornerRadius::same(10), "round: half its side");
    let name = words(&shapes, "sam-k").expect("the name is drawn");
    let said = words(&shapes, "opened an issue").expect("the words are drawn");
    let link = words(&shapes, "(studio/app#7)").expect("the link is drawn");
    let a_rect = avatar.rect;
    assert!((name.left() - a_rect.right() - 4.0).abs() < 1.5, "4 points after the avatar (its margin): {name:?} after {a_rect:?}");
    assert!((name.center().y - a_rect.center().y).abs() < 2.0, "in the middle of the avatar: {name:?} beside {a_rect:?}");
    for w in [said, link] {
        assert!((w.center().y - name.center().y).abs() < 1.0, "on the same line: {w:?} and {name:?}");
        assert!(w.left() >= name.right() - 1.0, "after the name: {w:?}");
    }
    // A picture in a line of text sits on its baseline: the words at its foot.
    let badge_shape = drawn(&shapes, 48.0, 48.0).expect("the badge at its size");
    let badge = badge_shape.rect;
    let checks = words(&shapes, "Checks:").expect("the badge's words");
    assert!(badge.left() >= checks.right() - 1.0, "after its words, on their line");
    assert!((checks.bottom() - badge.bottom()).abs() < 5.0, "the words at the badge's foot: {checks:?} beside {badge:?}");
    assert_eq!(badge_shape.corner_radius, egui::CornerRadius::ZERO, "square, as it sets nothing");
    let _ = std::fs::remove_dir_all(dir);
}
