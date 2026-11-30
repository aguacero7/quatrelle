// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! Pictures in an HTML body at the size and with the look its tags set, as a browser shows them.

use super::*;

/// Issue #10: pictures carry the size their `<img>` sets (attributes, or the style's, which wins),
/// each one its own when several share an address; none when nothing is set.
#[test]
fn pictures_carry_the_size_the_message_sets() {
    use layout::Width;
    let html = r#"<p><img src="cid:logo" width="200" height="50" alt="Studio">
        <img src="cid:hero" width="600" style="display:block; width:100%; max-width:600px; height:auto" alt="Hero">
        <img src="cid:dot" width="20" height="20" alt="">x
        <img src="cid:tall" height="100px" alt="H">
        <img src="cid:dot" width="40" alt="">y
        <img src="cid:plain" alt="P">
        <img src="cid:odd" width="-5" height="1e9" alt="O"></p>"#;
    let rich = html_to_rich(html);
    let sizes: Vec<(String, Option<ImageSize>)> = rich.iter().flatten().filter_map(|sp| Some((sp.image.clone()?, sp.image_size))).collect();
    let of = |src: &str, n: usize| sizes.iter().filter(|(s, _)| s == src).nth(n).and_then(|(_, z)| *z);
    assert_eq!(of("cid:logo", 0), Some(ImageSize { width: Some(Width::Px(200)), height: Some(50), max_width: None }));
    assert_eq!(of("cid:hero", 0), Some(ImageSize { width: Some(Width::Percent(100)), height: None, max_width: Some(600) }), "the style wins");
    assert_eq!(of("cid:dot", 0), Some(ImageSize { width: Some(Width::Px(20)), height: Some(20), max_width: None }));
    assert_eq!(of("cid:dot", 1), Some(ImageSize { width: Some(Width::Px(40)), height: None, max_width: None }), "each its own");
    assert_eq!(of("cid:tall", 0), Some(ImageSize { width: None, height: Some(100), max_width: None }));
    assert_eq!(of("cid:plain", 0), None);
    let odd = of("cid:odd", 0).unwrap_or_default();
    assert!(odd.width.is_none() && odd.height == Some(4000), "nonsense is left out or held to 4000: {odd:?}");
}

/// `auto` in the style overrules the tag's size, as in a browser: a logo written `width="600"
/// height="40"` and `width:100%; height:auto` came out across the whole window at the tag's
/// height, stretched. A percentage keeps the tag's width as its limit, and a length not read here
/// leaves the tag's (Word's inches).
#[test]
fn auto_in_the_style_overrules_the_tags_size() {
    use layout::Width;
    let html = r#"<p><img src="cid:logo" width="600" height="40" style="width:100%; height:auto !important" alt="L">
        <img src="cid:wide" width="600" height="40" style="width:auto" alt="W">
        <img src="cid:word" width="600" height="96" style="width:6.25in;height:1in" alt="S"></p>"#;
    let rich = html_to_rich(html);
    let of = |src: &str| rich.iter().flatten().find(|sp| sp.image.as_deref() == Some(src)).and_then(|sp| sp.image_size);
    assert_eq!(of("cid:logo"), Some(ImageSize { width: Some(Width::Percent(100)), height: None, max_width: Some(600) }));
    assert_eq!(of("cid:wide"), Some(ImageSize { width: None, height: Some(40), max_width: None }));
    assert_eq!(of("cid:word"), Some(ImageSize { width: Some(Width::Px(600)), height: Some(96), max_width: None }));
}

/// A picture sized in points or inches alone (as Outlook and Word write it, upstream issue #41)
/// takes that size, in pixels: it was left at the picture's own.
#[test]
fn a_picture_sized_in_points_takes_that_size() {
    use layout::Width;
    let rich = html_to_rich(
        r#"<p><img src="cid:pt" style="width:150pt;height:75pt" alt="P"><img src="cid:in" style="width:2in;max-width:3in" alt="I"></p>"#,
    );
    let of = |src: &str| rich.iter().flatten().find(|sp| sp.image.as_deref() == Some(src)).and_then(|sp| sp.image_size);
    assert_eq!(of("cid:pt"), Some(ImageSize { width: Some(Width::Px(200)), height: Some(100), max_width: None }));
    assert_eq!(of("cid:in"), Some(ImageSize { width: Some(Width::Px(192)), height: None, max_width: Some(288) }));
}

/// A picture's size is matched to it by its address as a browser reads it, as the converter reads
/// it: a forge's avatar at `…?s=20&amp;v=4` takes the 20 by 20 its tag sets, in a line of text and
/// in a table's cell (written again from the layout's tree); it was left at its own size (420
/// pixels, as a forge serves its avatars), the `&amp;` of its tag never matching the `&` of its
/// picture.
#[test]
fn a_pictures_size_follows_its_address_as_a_browser_reads_it() {
    use layout::Width;
    let avatar =
        r#"<img height="20" width="20" style="border-radius:50%; margin-right: 4px;" src="https://avatars.forge.example/u/4821?s=20&amp;v=4" />"#;
    let html = format!(
        r#"<div style="display: flex; flex-wrap: wrap; align-items: center">{avatar}<strong>sam-k</strong> opened an issue</div>
        <p><img src="https://forge.example/a&#38;b.png" width="30" alt="A"></p>"#
    );
    let rich = html_to_rich(&html);
    let of = |src: &str| rich.iter().flatten().find(|sp| sp.image.as_deref() == Some(src)).and_then(|sp| sp.image_size);
    let avatar_src = "https://avatars.forge.example/u/4821?s=20&v=4";
    assert_eq!(of(avatar_src).map(|z| (z.width, z.height)), Some((Some(Width::Px(20)), Some(20))), "{rich:?}");
    assert_eq!(of("https://forge.example/a&b.png").and_then(|z| z.width), Some(Width::Px(30)));
    let mut laid = layout::html_layout(&format!("<table><tr><td>{avatar}</td><td><p>sam-k opened an issue</p></td></tr></table>"));
    let mut sized = Vec::new();
    layout::each_span(&mut laid, &mut |sp| {
        if sp.image.as_deref() == Some(avatar_src) {
            sized.push(sp.image_size.map(|z| (z.width, z.height)));
        }
    });
    assert_eq!(sized, [Some((Some(Width::Px(20)), Some(20)))], "{laid:?}");
}
