// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! A message's HTML that a server made of its text: a draft or a message kept in plain text
//! comes back from some servers with an HTML part beside its text, a `<pre>` holding that same
//! text (gromox's text-to-HTML writes one; Exchange can too). Read as HTML, it showed in a
//! fixed-width font, a draft written in the usual one taken up again so. Such an HTML is the text
//! part: the message is read, and taken up again, as the text it is.
//!
//! The rule is tolerant: the HTML holds one `<pre>` and nothing else to see (its head, comments,
//! the tags around it), and the `<pre>`'s words, its tags taken out and its character references
//! read, are the text part's, whatever the lines and spaces between them (a flowed text part is
//! joined into longer lines). Anything more (a picture, a table, words outside the `<pre>`, words
//! of its own) and the HTML is the message's, as before.

use super::parts::part_text;
use mail_parser::{MessageRef, PartKind};

/// The most of an HTML part looked at: a bigger one is taken as HTML.
const PRE_MAX: usize = 4 << 20;

/// Tags that show something without words: one beside the `<pre>` makes the HTML more than text.
const SHOWS: [&str; 16] = [
    "img", "svg", "picture", "video", "audio", "iframe", "object", "embed", "table", "hr", "input", "button", "canvas", "form", "textarea", "select",
];

/// Whether a message's HTML body is real HTML: not text standing in for it (mail-parser lists
/// text parts among the HTML bodies, made HTML), nor its text part made HTML by a server
/// ([`made_of_its_text`]).
pub(crate) fn html_is_real(m: MessageRef<'_>) -> bool {
    m.html_body().any(|p| crate::is_html(&p)) && !made_of_its_text(m)
}

/// Whether a message's only HTML part is its text part in a `<pre>`, as a server makes one.
fn made_of_its_text(m: MessageRef<'_>) -> bool {
    if m.html_body().count() != 1 {
        return false;
    }
    let Some(text) = m.text_body().next().filter(|p| matches!(p.kind(), PartKind::Text)).and_then(part_text) else { return false };
    let Some(html) = m.html_body().next().filter(|p| matches!(p.kind(), PartKind::Html)).and_then(part_text) else { return false };
    html.len() <= PRE_MAX && pre_only(&html).is_some_and(|words| words.split_whitespace().eq(text.split_whitespace()))
}

/// The words of the one `<pre>` an HTML is made of (its tags taken out, its character references
/// read), when there is nothing else to see in it.
pub(super) fn pre_only(html: &str) -> Option<String> {
    // Most HTML has no `<pre>`: looked for before anything is copied.
    if !html.as_bytes().windows(4).any(|w| w.eq_ignore_ascii_case(b"<pre")) {
        return None;
    }
    // Lower case byte for byte: the same offsets in both.
    let lower = html.to_ascii_lowercase();
    let open = tag_at(&lower, "<pre", 0)?;
    if tag_at(&lower, "<pre", open + 4).is_some() {
        return None;
    }
    let inner_from = open + lower.get(open..)?.find('>')? + 1;
    let close = lower.rfind("</pre")?;
    if close < inner_from {
        return None;
    }
    let after_from = close + lower.get(close..)?.find('>')? + 1;
    let (before, inner, after) = (lower.get(..open)?, html.get(inner_from..close)?, lower.get(after_from..)?);
    if !nothing_to_see(before) || !nothing_to_see(after) {
        return None;
    }
    let words = without_tags(inner)?;
    Some(crate::html::decode_refs(&words, crate::html::Refs::Value).into_owned())
}

/// Where the tag `name` (`<pre`, lower case) starts in `lower` from `from`: followed by `>`, a
/// space or `/`, not a longer name (`<prefix`).
fn tag_at(lower: &str, name: &str, from: usize) -> Option<usize> {
    let mut at = from;
    loop {
        let i = at + lower.get(at..)?.find(name)?;
        let next = lower.as_bytes().get(i + name.len()).copied();
        if next.is_none_or(|c| c == b'>' || c == b'/' || c.is_ascii_whitespace()) {
            return Some(i);
        }
        at = i + name.len();
    }
}

/// Whether lower-case HTML around the `<pre>` shows nothing: no words once its comments, its
/// head, its style sheets and its tags are taken out, and none of the tags that show something.
fn nothing_to_see(lower: &str) -> bool {
    let mut rest = lower.to_string();
    for (open, close) in [("<!--", "-->"), ("<head", "</head>"), ("<style", "</style>"), ("<title", "</title>"), ("<script", "</script>")] {
        rest = cut_between(&rest, open, close);
    }
    let Some(text) = without_tags(&rest) else { return false };
    if !crate::html::decode_refs(&text, crate::html::Refs::Value).trim().is_empty() {
        return false;
    }
    !SHOWS.iter().any(|t| tag_at(&rest, &format!("<{t}"), 0).is_some())
}

/// `s` without what runs from each `open` to the next `close` (to the end when it isn't closed).
fn cut_between(s: &str, open: &str, close: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find(open) {
        out.push_str(rest.get(..i).unwrap_or(""));
        let after = rest.get(i + open.len()..).unwrap_or("");
        rest = match after.find(close) {
            Some(j) => after.get(j + close.len()..).unwrap_or(""),
            None => "",
        };
    }
    out.push_str(rest);
    out
}

/// `s`'s text, its tags taken out; `None` when a tag in it shows something ([`SHOWS`]).
fn without_tags(s: &str) -> Option<String> {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        out.push_str(rest.get(..i).unwrap_or(""));
        let tag = rest.get(i + 1..).unwrap_or("");
        let end = tag.find('>').unwrap_or(tag.len());
        let name: String = tag.get(..end).unwrap_or("").trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        if SHOWS.iter().any(|t| name.eq_ignore_ascii_case(t)) {
            return None;
        }
        rest = tag.get(end + 1..).unwrap_or("");
    }
    out.push_str(rest);
    Some(out)
}
