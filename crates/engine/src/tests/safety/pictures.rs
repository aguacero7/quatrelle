// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Engine tests: a message's pictures from the web are asked for only as File › Options ›
//! Privacy says, or once the user asks; its tracking pictures never.

use super::*;

/// A notification as a code forge sends one, written here: an avatar 20 by 20 beside the words
/// in a flexbox row (its address with `&amp;`, as the forge writes it), a counter's pixel at the
/// end, and a picture written into the message itself (`data:`).
const NOTIFICATION: &str = r#"<div style="display: flex; flex-wrap: wrap; white-space: pre-wrap; align-items: center; "><img height="20" width="20" style="border-radius:50%; margin-right: 4px;" decoding="async" src="https://avatars.forge.example/u/4821?s=20&amp;v=4" /><strong>sam-k</strong> opened an issue <a href="https://forge.example/studio/app/issues/7">(studio/app#7)</a></div>
<p dir="auto">The search box forgets the last query.</p>
<p><img src="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==" width="8" height="8" alt="dot"></p>
<p style="font-size:small;color:#666;">&mdash;<br />Reply to this email directly.<img src="https://forge.example/notifications/beacon/AB12.gif" height="1" width="1" alt="" /></p>"#;

/// The avatar's address as a browser reads it.
const AVATAR: &str = "https://avatars.forge.example/u/4821?s=20&v=4";

/// The pictures asked of the network since the last look.
fn asked(s: &mut Session) -> Vec<String> {
    s.take_jobs().into_iter().filter_map(|j| if let Job::FetchUrl { url } = j { Some(url) } else { None }).collect()
}

/// The forge's notification, from a stranger: nothing on the web is asked for as it opens, by
/// default (pictures from the people known) nor "only when I ask"; with "always" (the setting
/// that showed a real avatar), the avatar alone, never the counter's pixel nor the picture the
/// message carries; asked for once, the same.
#[test]
fn a_notifications_pictures_load_only_as_the_setting_says() {
    let mut s = sample_session("notification-pictures");
    s.take_jobs();
    deliver(&mut s, 31, ("Forge", "notifications@forge.example"), "[studio/app] Search forgets (Issue #7)", Some(NOTIFICATION));
    let p = s.reading.as_ref().and_then(|r| r.parsed.clone()).unwrap();
    assert_eq!(p.trackers.pictures, ["https://forge.example/notifications/beacon/AB12.gif"], "the pixel is a tracking picture");
    assert_eq!(s.remote_pictures(), [AVATAR], "the one picture that may load");
    assert_eq!(s.prefs.pictures, crate::PictureLoading::Known);
    assert!(asked(&mut s).is_empty(), "a stranger, by default: nothing loads as it opens");
    assert!(!s.pictures_allowed());
    s.run("view.pictures", &json!({"value": "ask"})).unwrap();
    s.run("list.open", &json!({"key": s.reading.as_ref().unwrap().key.to_id()})).unwrap();
    assert!(asked(&mut s).is_empty(), "only when asked: nothing");
    // Always, as Outlook can: the avatar, at once and on opening again; never the pixel.
    s.run("view.pictures", &json!({"value": "always"})).unwrap();
    assert_eq!(asked(&mut s), [AVATAR], "always: the avatar alone");
    s.pictures.clear();
    s.run("list.open", &json!({"key": s.reading.as_ref().unwrap().key.to_id()})).unwrap();
    assert_eq!(asked(&mut s), [AVATAR], "and so as it opens");
    // Asked for, the setting back at its default: the same.
    s.run("view.pictures", &json!({"value": "known"})).unwrap();
    s.pictures.clear();
    s.run("list.open", &json!({"key": s.reading.as_ref().unwrap().key.to_id()})).unwrap();
    assert!(asked(&mut s).is_empty());
    s.run("message.showPictures", &json!({})).unwrap();
    assert_eq!(asked(&mut s), [AVATAR], "asked for: the avatar alone");
    done(s);
}
