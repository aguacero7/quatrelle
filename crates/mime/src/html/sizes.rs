// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! The pictures of an HTML body as its tags size them: their width and height, the tag's or its
//! style's, each matched to its picture in the text by its address as a browser reads it.

use super::*;

/// A picture's size as the message sets it, by its `width` and `height` or its style's (CSS
/// pixels; a width can be a share of the space it's in), as Outlook and browsers show it: a
/// picture twice as big as it says (a sharp one for screens that have the pixels) shows at the
/// size it says, and the layout around it stays as it was made (issue #10).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageSize {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<layout::Width>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// `max-width` in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_width: Option<u32>,
}

/// Most pictures whose sizes are read from one piece of HTML.
const MAX_SIZED: usize = 2000;

/// A length in CSS pixels (`300`, `300px`, `225pt`, `3.125in`), at most 4000; `None` for anything
/// else (`auto`, `50%`, a length below nothing).
fn css_px(v: &str) -> Option<u32> {
    layout::length_px(v).filter(|n| *n >= 0.0).map(|n| n.min(4000.0) as u32)
}

/// A picture's width as written (`300`, `300px`, `50%`).
fn picture_width(v: &str) -> Option<layout::Width> {
    let v = v.trim();
    match v.strip_suffix('%') {
        Some(p) => p.trim().parse::<f32>().ok().filter(|p| p.is_finite() && *p > 0.0).map(|p| layout::Width::Percent(p.min(100.0) as u8)),
        None => css_px(v).map(layout::Width::Px),
    }
}

/// A picture's address (its `src`, as written) as a browser reads it, as the text's converter
/// reads it too: `&amp;` and every other character reference decoded (a forge's avatar, at
/// `…?s=20&amp;v=4`, wasn't matched to its picture, which showed at its own size). Without a
/// tokenizer: the message's reads of its addresses are counted ([`pictures::MAX_DECODED`]).
fn address(raw: &str) -> String {
    decode_refs(raw.trim(), Refs::Value).trim().to_string()
}

/// The size each `<img>` of `html` sets, in order, with its address (`src`) as a browser reads it.
pub(crate) fn picture_sizes(html: &str) -> Vec<(String, ImageSize)> {
    let mut out = Vec::new();
    pictures::img_tags(html, |tag, _| {
        let Some(src) = tag_attr(tag, "src").map(address).filter(|s| !s.is_empty()) else { return true };
        let style = tag_attr(tag, "style").map(css::declarations).unwrap_or_default();
        // The one that counts, as in CSS ([`css::pick`]): the last marked `!important`, else the last.
        let css = |prop: &str| css::pick(&style, prop);
        // The style's size wins over the attributes', as in a browser: `auto` too, which leaves
        // the side to the picture's shape. A length not read here (Word's inches) leaves the tag's.
        let auto = |prop: &str| css(prop).is_some_and(|v| v.trim().eq_ignore_ascii_case("auto"));
        let width = css("width").and_then(picture_width).or_else(|| tag_attr(tag, "width").and_then(picture_width)).filter(|_| !auto("width"));
        let height = css("height").and_then(css_px).or_else(|| tag_attr(tag, "height").and_then(css_px)).filter(|_| !auto("height"));
        // A share of a box as wide as the tag says, when the style's is a percentage: the width
        // the message was made for, and the most Outlook, which reads only the tag, would show.
        let made_for = match width {
            Some(layout::Width::Percent(_)) => tag_attr(tag, "width").and_then(css_px),
            _ => None,
        };
        let max_width = css("max-width").and_then(css_px).or(made_for);
        out.push((src.to_string(), ImageSize { width, height, max_width }));
        out.len() < MAX_SIZED
    });
    out
}

/// Each picture of `lines` given the size its `<img>` sets: the pictures with one address in
/// turn, in order (the converter keeps them in the order they're written).
pub(super) fn size_pictures(lines: &mut RichText, sizes: Vec<(String, ImageSize)>) {
    if sizes.is_empty() {
        return;
    }
    let mut by_src: HashMap<String, VecDeque<ImageSize>> = HashMap::new();
    for (src, size) in sizes {
        by_src.entry(src).or_default().push_back(size);
    }
    let mut last: HashMap<String, ImageSize> = HashMap::new();
    for sp in lines.iter_mut().flatten() {
        let Some(src) = sp.image.as_deref().map(str::trim) else { continue };
        let size = by_src.get_mut(src).and_then(VecDeque::pop_front).or_else(|| last.get(src).copied());
        if let Some(size) = size {
            last.insert(src.to_string(), size);
            sp.image_size = (size != ImageSize::default()).then_some(size);
        }
    }
}
