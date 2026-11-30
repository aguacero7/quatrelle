// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! Paragraphs spaced as a browser spaces them. The text converter parts every two paragraphs
//! (`<p>`) with an empty line, whatever their margins; a browser parts them by their margins, and
//! the style sheet of Word and Outlook gives every paragraph none (`p.MsoNormal {margin:0cm}`):
//! one line under the other. A paragraph whose margins above and below are none is handed to the
//! converter as a plain block (`<div>`), which it doesn't part; an empty one
//! (`<p class=MsoNormal>&nbsp;</p>`) still makes its empty line, and one that sets no margin keeps
//! a browser's (its empty line).

use std::borrow::Cow;

use super::*;

/// Word's and Outlook's paragraphs (`class=MsoNormal`) have no space between them (their style
/// sheet, which a copied fragment leaves behind, says so): as lines, not paragraphs.
pub(crate) fn word_paragraphs(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    if !lower.contains("mso") {
        return html.to_string();
    }
    let mut out = String::with_capacity(html.len());
    let mut i = 0;
    while let Some(off) = lower.get(i..).and_then(|rest| rest.find('<')) {
        let at = i + off;
        out.push_str(html.get(i..at).unwrap_or(""));
        let tag = lower.get(at..).unwrap_or("");
        let after = |n: usize| tag.as_bytes().get(n).is_none_or(|c| c.is_ascii_whitespace() || matches!(c, b'>' | b'/'));
        if tag.starts_with("<p") && after(2) {
            out.push_str("<div");
            i = at + 2;
        } else if tag.starts_with("</p") && after(3) {
            out.push_str("</div");
            i = at + 3;
        } else {
            out.push('<');
            i = at + 1;
        }
    }
    out.push_str(html.get(i..).unwrap_or(""));
    out
}

/// Elements opened in a paragraph made a block that are kept track of, at most (past them, an
/// end is taken for that of an element around the paragraph, which ends it).
const MAX_INNER: usize = 256;

/// Elements whose start ends a paragraph left open, as a browser reads them (HTML's "close a p
/// element"). Not a table: mail is read in quirks mode, where a table goes in the paragraph.
fn ends_a_paragraph(name: &str) -> bool {
    matches!(
        name,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "center"
            | "dd"
            | "details"
            | "dialog"
            | "dir"
            | "div"
            | "dl"
            | "dt"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "hgroup"
            | "hr"
            | "li"
            | "listing"
            | "main"
            | "menu"
            | "nav"
            | "ol"
            | "p"
            | "plaintext"
            | "pre"
            | "search"
            | "section"
            | "summary"
            | "ul"
            | "xmp"
    )
}

/// `html` with its paragraphs of no margin ([`crate::css::no_margin`], by their own style: the
/// message's style sheet is written on its elements before) made plain blocks, as the module
/// says. A paragraph left open ends where a browser ends it (at another paragraph or a block, or
/// at the end of an element around it), so that what follows isn't moved into the block. Tags in
/// comments, style sheets and scripts are left as they are. `html` itself when nothing changes.
pub(super) fn tight_paragraphs(html: &str) -> Cow<'_, str> {
    if !html.as_bytes().windows(6).any(|w| w.eq_ignore_ascii_case(b"margin")) {
        return Cow::Borrowed(html);
    }
    // What is written in place of `html[from..to]`.
    let mut edits: Vec<(usize, usize, &'static str)> = Vec::new();
    // While a paragraph made a block is open: the elements opened in it since, by name.
    let mut open: Option<Vec<String>> = None;
    deep::read(html, |found| {
        let deep::Found::Tag(name, end, range) = found else { return true };
        // Where the element's name is written (past `<`, or `</`).
        let name_at = range.start + if end { 2 } else { 1 };
        if let Some(inner) = open.as_mut() {
            if end && name == "p" {
                edits.push((name_at, name_at + 1, "div"));
                open = None;
                return true;
            }
            if end {
                match inner.iter().rposition(|n| n == name) {
                    Some(i) => inner.truncate(i),
                    // The end of an element around it: the paragraph ends first.
                    None => {
                        edits.push((range.start, range.start, "</div>"));
                        open = None;
                    }
                }
                return true;
            }
            if !ends_a_paragraph(name) {
                if !void(name) && inner.len() < MAX_INNER {
                    inner.push(name.to_string());
                }
                return true;
            }
            edits.push((range.start, range.start, "</div>"));
            open = None;
        }
        if !end && name == "p" && html.get(range.clone()).and_then(|tag| tag_attr(tag, "style")).is_some_and(crate::css::no_margin) {
            edits.push((name_at, name_at + 1, "div"));
            open = Some(Vec::new());
        }
        true
    });
    if edits.is_empty() {
        return Cow::Borrowed(html);
    }
    let mut out = String::with_capacity(html.len() + edits.len() * 4);
    let mut at = 0;
    for (from, to, what) in edits {
        out.push_str(html.get(at..from).unwrap_or(""));
        out.push_str(what);
        at = to;
    }
    out.push_str(html.get(at..).unwrap_or(""));
    Cow::Owned(out)
}

#[cfg(test)]
mod tests;
