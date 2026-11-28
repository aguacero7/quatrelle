// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! Issue #274: Archive among a row's buttons, as chosen in File › Options; Snooze beside a
//! message's Reply and Forward; and Snooze to a time of the user's own.

use super::*;
use egui::accesskit::Role;

/// Every AccessKit node drawn: its role, its label, its bounds.
fn nodes(ctx: &egui::Context, a: &mut MailApp) -> Vec<(Role, Option<String>, Option<egui::Rect>)> {
    let input = RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SIZE)), ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| a.ui(ui));
    out.textures_delta.clear();
    out.platform_output
        .accesskit_update
        .map(|u| u.nodes)
        .unwrap_or_default()
        .iter()
        .map(|(_, n)| {
            (
                n.role(),
                n.label().map(str::to_string),
                n.bounds().map(|b| egui::Rect::from_min_max(egui::pos2(b.x0 as f32, b.y0 as f32), egui::pos2(b.x1 as f32, b.y1 as f32))),
            )
        })
        .collect()
}

/// The list's rows, top to bottom.
fn rows(ctx: &egui::Context, a: &mut MailApp) -> Vec<egui::Rect> {
    let mut r: Vec<egui::Rect> = nodes(ctx, a).into_iter().filter(|(role, _, _)| *role == Role::ListItem).filter_map(|(_, _, b)| b).collect();
    r.sort_by(|x, y| x.min.y.total_cmp(&y.min.y));
    r
}

/// The buttons `row` shows under the pointer, by name and where.
fn row_buttons(ctx: &egui::Context, a: &mut MailApp, row: egui::Rect) -> Vec<(String, egui::Pos2)> {
    frame(ctx, a, vec![Event::PointerMoved(row.center())]);
    nodes(ctx, a)
        .into_iter()
        .filter(|(role, _, _)| *role == Role::Button)
        .filter_map(|(_, l, b)| Some((l?, b.map(|r| r.center())?)))
        .filter(|(_, c)| row.contains(*c))
        .collect()
}

/// A row shows the buttons chosen, Delete, Flag and Mark read until then; Archive and Pin act on
/// that message alone, as the others do (issue #216).
#[test]
fn a_rows_buttons_are_the_ones_chosen() {
    let (mut a, dir) = app("row-buttons-chosen");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![key(Key::Home, Modifiers::NONE)]);
    let selected = a.session.selection.clone();
    let names = |b: &[(String, egui::Pos2)]| b.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>();
    let third = rows(&ctx, &mut a)[2];
    let shown = names(&row_buttons(&ctx, &mut a, third));
    assert!(shown.iter().any(|n| n == "Delete") && shown.iter().any(|n| n == "Flag"), "Delete and Flag at first: {shown:?}");
    assert!(!shown.iter().any(|n| n == "Archive"), "{shown:?}");

    a.run("options.rowActions", json!({"actions": ["delete", "archive", "pin"]}));
    let third = rows(&ctx, &mut a)[2];
    let target = a.session.row_keys()[2].clone();
    let buttons = row_buttons(&ctx, &mut a, third);
    let shown = names(&buttons);
    for want in ["Delete", "Archive", "Pin"] {
        assert!(shown.iter().any(|n| n == want), "{want}: {shown:?}");
    }
    assert!(!shown.iter().any(|n| n == "Flag" || n.starts_with("Mark ")), "only those chosen: {shown:?}");
    let at = |b: &[(String, egui::Pos2)], name: &str| b.iter().find(|(n, _)| n == name).map(|(_, c)| *c).unwrap();
    click_at(&ctx, &mut a, at(&buttons, "Pin"), 1, SIZE);
    frame(&ctx, &mut a, vec![]);
    assert!(a.session.summary(&target).unwrap().flags.pinned(), "that message pinned");
    assert_eq!(a.session.selection, selected, "the selection stays");

    // Pinned, it's at the top: Archive the third row as it is now.
    let third = rows(&ctx, &mut a)[2];
    let target = a.session.row_keys()[2].clone();
    let subject = a.session.summary(&target).unwrap().subject.clone();
    let buttons = row_buttons(&ctx, &mut a, third);
    click_at(&ctx, &mut a, at(&buttons, "Archive"), 1, SIZE);
    frame(&ctx, &mut a, vec![]);
    assert!(a.session.summary(&target).is_none(), "out of the Inbox");
    let archive = a.session.account("sample").unwrap().folder(quatrelle_engine::model::FolderRole::Archive).unwrap().path.clone();
    assert!(a.session.folder_state("sample", &archive).messages.iter().any(|m| m.subject == subject), "into the Archive");
    assert_eq!(a.session.selection, selected, "the selection stays");
    let _ = std::fs::remove_dir_all(dir);
}

/// Snooze is among the message's own buttons; its menu's Choose a date… takes a day and time of
/// the user's own, and won't take one past.
#[test]
fn a_message_is_snoozed_from_beside_it_to_a_time_chosen() {
    let (mut a, dir) = app("snooze-chosen");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![key(Key::Home, Modifiers::NONE)]);
    let open = a.session.reading.as_ref().map(|r| r.key.clone()).expect("a message open");
    // The ribbon has a Snooze too: the message's is the lowest.
    let snooze = nodes(&ctx, &mut a)
        .into_iter()
        .filter(|(r, l, _)| *r == Role::Button && l.as_deref() == Some("Snooze"))
        .filter_map(|(_, _, b)| b.map(|b| b.center()))
        .max_by(|x, y| x.y.total_cmp(&y.y))
        .expect("Snooze beside the message");
    assert!(snooze.y > 150.0, "below the ribbon: {snooze:?}");
    click_at(&ctx, &mut a, snooze, 1, SIZE);
    frame(&ctx, &mut a, vec![]);
    let choose = nodes(&ctx, &mut a)
        .into_iter()
        .filter(|(_, l, _)| l.as_deref() == Some("Choose a date…"))
        .find_map(|(_, _, b)| b.map(|b| b.center()))
        .expect("Choose a date… in the menu");
    click_at(&ctx, &mut a, choose, 1, SIZE);
    frame(&ctx, &mut a, vec![]);
    let Some(Dialog::Snooze(f)) = &mut a.ui.dialog else { panic!("the form") };
    assert_eq!(f.subject, a.session.summary(&open).unwrap().subject);
    // Begun at the menu's Tomorrow, eight in the morning.
    let tomorrow = quatrelle_engine::model::dates::day_string(NOW.div_euclid(86_400) + 1);
    assert_eq!((f.date.as_str(), f.time.as_str()), (tomorrow.as_str(), "08:00"));
    f.date = quatrelle_engine::model::dates::day_string(NOW.div_euclid(86_400) - 1);
    frame(&ctx, &mut a, vec![]);
    assert!(settled_text_at(&ctx, &mut a, "Pick a time in the future.", SIZE).is_some(), "a day past isn't taken");
    let snooze_button = text_at(&frame_shapes(&ctx, &mut a, vec![], SIZE), "Snooze").expect("the form's Snooze");
    click_at(&ctx, &mut a, snooze_button, 1, SIZE);
    frame(&ctx, &mut a, vec![]);
    assert!(a.session.snoozes.is_empty() && a.ui.dialog.is_some(), "nor snoozed to");

    let Some(Dialog::Snooze(f)) = &mut a.ui.dialog else { panic!("the form") };
    f.date = "2026-10-20".into();
    f.time = "17:45".into();
    frame(&ctx, &mut a, vec![]);
    let snooze_button = text_at(&frame_shapes(&ctx, &mut a, vec![], SIZE), "Snooze").expect("the form's Snooze");
    click_at(&ctx, &mut a, snooze_button, 1, SIZE);
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_none(), "the form closed");
    let day = quatrelle_engine::model::dates::days_from_civil(2026, 10, 20);
    assert_eq!(a.session.snoozes.iter().map(|z| z.until).collect::<Vec<_>>(), [day * 86_400 + 17 * 3600 + 45 * 60]);
    assert!(a.session.summary(&open).is_none(), "out of the Inbox until then");
    let _ = std::fs::remove_dir_all(dir);
}
