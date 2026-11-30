// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! The empty lines around a text's words that a browser shows and the text converter drops (it
//! takes off a text's empty lines at its start and its end): Word's empty paragraphs
//! (`<p class=MsoNormal>&nbsp;</p>`) between a table and the text after it, or before one, and
//! at the start or the end of a cell, whose row is a line taller for it. A cell of nothing but
//! such paragraphs (a newsletter's spacer) still takes no room.

use super::*;

/// Empty lines kept around a text's words at most, on each side.
const MAX_ROOM: usize = 4;

/// The empty paragraphs of a text being gathered (its markup, until a box comes): those before
/// its first words and those after its last.
#[derive(Default)]
pub(super) struct Room {
    before: usize,
    after: usize,
    worded: bool,
}

impl Room {
    /// `k`, a part of the text, was gathered.
    pub(super) fn saw(&mut self, k: &Kid) {
        match k {
            Kid::El(n) if n.blank_paragraph() => {
                let side = if self.worded { &mut self.after } else { &mut self.before };
                *side = side.saturating_add(1);
            }
            Kid::El(n) if n.has_text(0) || n.has_picture(0) => (self.worded, self.after) = (true, 0),
            Kid::Text(t) if !t.trim().is_empty() => (self.worded, self.after) = (true, 0),
            _ => {}
        }
    }

    /// `lines`, the text's, with its empty paragraphs: those before its words when something comes
    /// before it (`boxed_before`: a box, or the cell's top), those after them when something comes
    /// after (`boxed_after`: a box, or the cell's bottom).
    pub(super) fn around(&self, lines: &mut RichText, boxed_before: bool, boxed_after: bool) {
        if boxed_before {
            lines.splice(0..0, std::iter::repeat_n(Vec::new(), self.before.min(MAX_ROOM)));
        }
        if boxed_after {
            lines.extend(std::iter::repeat_n(Vec::new(), self.after.min(MAX_ROOM)));
        }
    }

    /// The empty lines of a text of empty paragraphs alone.
    pub(super) fn alone(&self) -> usize {
        self.before
    }
}

impl Node {
    /// An empty paragraph a browser gives a line: a paragraph or a box holding no-break spaces
    /// alone (`&nbsp;`), in elements of words (`<o:p>`, `<span>`) or not; no picture, no line
    /// break, nothing hidden counted.
    fn blank_paragraph(&self) -> bool {
        fn spaces(n: &Node, depth: usize, nbsp: &mut bool) -> bool {
            if n.hidden() {
                return true;
            }
            if depth > MAX_DEPTH * 4 || matches!(n.tag.as_str(), "br" | "img" | "hr" | "table" | "input" | "svg" | "video" | "iframe" | "object") {
                return false;
            }
            n.kids.iter().all(|k| match k {
                Kid::Text(t) => {
                    *nbsp |= t.contains('\u{a0}');
                    t.chars().all(char::is_whitespace)
                }
                Kid::El(e) => spaces(e, depth + 1, nbsp),
            })
        }
        let mut nbsp = false;
        matches!(self.tag.as_str(), "p" | "div") && !self.hidden() && spaces(self, 0, &mut nbsp) && nbsp
    }
}
