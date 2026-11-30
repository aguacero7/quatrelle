// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! The pictures of an HTML body as its tags size them: their width and height (the tag's or its
//! style's), the room around them (`margin`), their corners (`border-radius`) and where they sit
//! in their line of text, as a browser shows them. Each is matched to its picture in the text by
//! its address as a browser reads it.

use super::*;

/// A picture's size as the message sets it, by its `width` and `height` or its style's (CSS
/// pixels; a width can be a share of the space it's in), as Outlook and browsers show it: a
/// picture twice as big as it says (a sharp one for screens that have the pixels) shows at the
/// size it says, and the layout around it stays as it was made (issue #10). With it, how it's
/// drawn there: its corners, the room around it, and its place in its line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageSize {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<layout::Width>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// `max-width` in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_width: Option<u32>,
    /// How round its corners are (`border-radius`): pixels, or a share of its size up to half
    /// (`50%`: a circle, as a code forge draws its avatars).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<layout::Width>,
    /// The room around it (`margin`, the tag's `hspace` and `vspace`): top, right, bottom and
    /// left, in pixels, at most [`MAX_MARGIN`] each.
    #[serde(default, skip_serializing_if = "no_margin")]
    pub margin: [u8; 4],
    /// Where it sits in its line of text.
    #[serde(default, skip_serializing_if = "on_baseline")]
    pub align: LineAlign,
}

/// Where a picture sits in its line of text, and the words beside it: its bottom on the line's
/// baseline, as a browser puts a picture (`vertical-align` unset, `bottom`, a flexbox row's
/// `align-items: baseline` or `flex-end`); in the middle (`vertical-align: middle`, a flexbox
/// row's `align-items: center`); or at the top (`vertical-align: top`, a flexbox row that sets
/// nothing, its pictures at its top).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineAlign {
    #[default]
    Baseline,
    Middle,
    Top,
}

fn no_margin(m: &[u8; 4]) -> bool {
    *m == [0; 4]
}

fn on_baseline(a: &LineAlign) -> bool {
    *a == LineAlign::Baseline
}

/// Most pictures whose sizes are read from one piece of HTML.
const MAX_SIZED: usize = 2000;

/// The most room on one side of a picture, in pixels.
pub const MAX_MARGIN: u8 = 64;

/// Most boxes kept open around the pictures while their sizes are read: past them, a picture in a
/// deeper one is taken to be in the deepest kept.
const MAX_BOXES: usize = 64;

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

/// The elements that sit in a line of text: a picture in one is in the line of the box around it.
fn in_line(tag: &str) -> bool {
    matches!(
        tag,
        "a" | "abbr"
            | "b"
            | "bdi"
            | "bdo"
            | "big"
            | "cite"
            | "code"
            | "del"
            | "dfn"
            | "em"
            | "font"
            | "i"
            | "ins"
            | "kbd"
            | "label"
            | "mark"
            | "nobr"
            | "q"
            | "s"
            | "samp"
            | "small"
            | "span"
            | "strike"
            | "strong"
            | "sub"
            | "sup"
            | "time"
            | "tt"
            | "u"
            | "var"
    )
}

/// A box open around the pictures that follow: its name, and how it lines its children up when
/// it's a flexbox row (`None` for any other box).
struct Around {
    name: String,
    row: Option<LineAlign>,
}

/// How a flexbox row lines up its children across (`align-items`, or a picture's own
/// `align-self`); `None` for a value that says nothing here (`auto`).
fn across(v: &str) -> Option<LineAlign> {
    match v.trim().to_ascii_lowercase().as_str() {
        "center" => Some(LineAlign::Middle),
        "flex-start" | "start" | "self-start" | "stretch" | "normal" => Some(LineAlign::Top),
        "flex-end" | "end" | "self-end" | "baseline" | "first baseline" | "last baseline" => Some(LineAlign::Baseline),
        _ => None,
    }
}

/// The box a tag opens as a flexbox row (`display: flex` or `inline-flex`, not in a column):
/// how it lines its children up, a browser's `stretch` putting a picture at its top; `None`
/// for any other box.
fn flex_row(tag: &str) -> Option<LineAlign> {
    let style = tag_attr(tag, "style").filter(|s| s.to_ascii_lowercase().contains("flex"))?;
    let decls = css::declarations(style);
    let display = css::pick(&decls, "display")?.trim().to_ascii_lowercase();
    if display != "flex" && display != "inline-flex" {
        return None;
    }
    if css::pick(&decls, "flex-direction").is_some_and(|d| d.trim().to_ascii_lowercase().starts_with("column")) {
        return None;
    }
    Some(css::pick(&decls, "align-items").and_then(across).unwrap_or(LineAlign::Top))
}

/// Where a picture sits in its line by its own `vertical-align` (`None`: one that says nothing
/// here), or by the tag's old `align` (`absmiddle`; not `left` or `right`, which float it).
fn vertical(v: &str) -> Option<LineAlign> {
    match v.trim().to_ascii_lowercase().as_str() {
        "middle" | "absmiddle" | "center" => Some(LineAlign::Middle),
        "top" | "text-top" | "texttop" => Some(LineAlign::Top),
        "baseline" | "bottom" | "text-bottom" | "absbottom" | "sub" | "super" => Some(LineAlign::Baseline),
        _ => None,
    }
}

/// Pixels of room on one side of a picture: never below nothing (`auto`, a negative margin),
/// at most [`MAX_MARGIN`].
fn margin_px(v: &str) -> u8 {
    layout::length_px(v).map_or(0, |n| n.round().clamp(0.0, f32::from(MAX_MARGIN)) as u8)
}

/// The room around a picture: the tag's `hspace` and `vspace`, then its style's `margin` and
/// sides in order, those marked `!important` last, as CSS picks them.
fn margin(tag: &str, style: &[css::Decl]) -> [u8; 4] {
    let mut m = [0u8; 4];
    if let Some(h) = tag_attr(tag, "hspace").map(margin_px) {
        m[1] = h;
        m[3] = h;
    }
    if let Some(v) = tag_attr(tag, "vspace").map(margin_px) {
        m[0] = v;
        m[2] = v;
    }
    let sides = ["margin-top", "margin-right", "margin-bottom", "margin-left"];
    for d in style.iter().filter(|d| !d.important).chain(style.iter().filter(|d| d.important)) {
        if d.prop == "margin" {
            let words: Vec<&str> = d.value.split_whitespace().take(5).collect();
            let each = match words.as_slice() {
                [a] => [*a; 4],
                [a, b] => [*a, *b, *a, *b],
                [a, b, c] => [*a, *b, *c, *b],
                [a, b, c, e] => [*a, *b, *c, *e],
                _ => continue,
            };
            m = each.map(margin_px);
        } else if let Some(i) = sides.iter().position(|s| *s == d.prop)
            && let Some(side) = m.get_mut(i)
        {
            *side = margin_px(&d.value);
        }
    }
    m
}

/// How round a picture's corners are (`border-radius`, its first value): a share of its size,
/// up to half, or pixels (at most 4000); `None` for square ones.
fn radius(style: &[css::Decl]) -> Option<layout::Width> {
    let v = css::pick(style, "border-radius")?;
    let first = v.split(|c: char| c == '/' || c.is_whitespace()).find(|w| !w.is_empty())?;
    if let Some(p) = first.strip_suffix('%') {
        let p = p.trim().parse::<f32>().ok().filter(|p| p.is_finite() && *p >= 1.0)?;
        return Some(layout::Width::Percent(p.min(50.0) as u8));
    }
    css_px(first).filter(|px| *px >= 1).map(layout::Width::Px)
}

/// A picture's address (its `src`, as written) as a browser reads it, as the text's converter
/// reads it too: `&amp;` and every other character reference decoded (a forge's avatar, at
/// `…?s=20&amp;v=4`, wasn't matched to its picture, which showed at its own size). Without a
/// tokenizer: the message's reads of its addresses are counted ([`pictures::MAX_DECODED`]).
fn address(raw: &str) -> String {
    decode_refs(raw.trim(), Refs::Value).trim().to_string()
}

/// The size each `<img>` of `html` sets, in order, with its address (`src`) as a browser reads it,
/// and how it's drawn: where it sits in its line by the box it's in (a flexbox row's alignment)
/// or by its own.
pub(crate) fn picture_sizes(html: &str) -> Vec<(String, ImageSize)> {
    let mut out = Vec::new();
    // The boxes open around what comes next (not the elements in a line of text).
    let mut boxes: Vec<Around> = Vec::new();
    let mut templates = 0usize;
    deep::tags(html, |name, end, range| {
        let tag = html.get(range).unwrap_or_default();
        match name {
            "template" if end => templates = templates.saturating_sub(1),
            "template" => templates = templates.saturating_add(1),
            // A template's content is never shown.
            _ if templates > 0 => {}
            "img" | "image" if !end => {
                let Some(src) = tag_attr(tag, "src").map(address).filter(|s| !s.is_empty()) else { return true };
                let size = sized(tag, boxes.last().and_then(|b| b.row));
                out.push((src, size));
                return out.len() < MAX_SIZED;
            }
            n if void(n) || in_line(n) => {}
            n if end => {
                if let Some(at) = boxes.iter().rposition(|b| b.name == n) {
                    boxes.truncate(at);
                }
            }
            n => {
                if boxes.len() < MAX_BOXES {
                    boxes.push(Around { name: n.to_string(), row: flex_row(tag) });
                }
            }
        }
        true
    });
    out
}

/// What an `<img>` tag sets of its size and look, in a flexbox row lining its children up so
/// (`row`) or in a line of text (`None`).
fn sized(tag: &str, row: Option<LineAlign>) -> ImageSize {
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
    // In a flexbox row, as the row lines it up (its own `align-self` first); in a line of text,
    // as it says.
    let align = match row {
        Some(row) => css("align-self").and_then(across).unwrap_or(row),
        None => css("vertical-align").and_then(vertical).or_else(|| tag_attr(tag, "align").and_then(vertical)).unwrap_or_default(),
    };
    ImageSize { width, height, max_width, radius: radius(&style), margin: margin(tag, &style), align }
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
