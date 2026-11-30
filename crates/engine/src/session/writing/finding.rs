// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Find and Replace in a message being written, as Outlook's Format Text › Editing has them.
//! What's looked for is looked for in the message's own text and the blocks of text of the
//! original kept under a reply, in reading order ([`QuotePoint`]'s numbers), or in its subject;
//! capitals told apart or not (accents always count, as Outlook counts them), whole words only or
//! not; from a place, forward or back, going on from the other end when it gets to one. A
//! replacement takes the look of the text it replaces; Replace All replaces every find in one go.
//! A table pasted into the text is never part of a find (its text stands for it there), nor is a
//! picture's or the signature's mark (neither can be looked for). The editor keeps what a
//! replacement did as one step to undo.
//!
//! Hostile: what's looked for and what goes in its place come from the commands' params. Each is
//! one line of at most [`FIND_MAX`] characters, with no control character but a tab and no mark
//! of a picture, the signature or a rule (private-use characters). A message's text is looked
//! through in linear time, and at most [`REPLACE_ALL_MAX`] finds are replaced at once.

use std::borrow::Cow;
use std::ops::Range;

use mime::rich::{self, Styles};

use super::*;

/// The longest text looked for, or put in its place, in characters.
pub const FIND_MAX: usize = 255;
/// The most finds Replace All replaces at once (the rest are left, and it says so).
pub const REPLACE_ALL_MAX: usize = 10_000;

/// Where Find looks: the message's text (its own, and the original's blocks under a reply), or
/// its subject.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FindIn {
    #[default]
    Body,
    Subject,
}

impl FindIn {
    /// Its name in the commands' params.
    pub fn name(self) -> &'static str {
        match self {
            FindIn::Body => "body",
            FindIn::Subject => "subject",
        }
    }

    pub fn from_name(name: &str) -> Option<FindIn> {
        match name {
            "body" => Some(FindIn::Body),
            "subject" => Some(FindIn::Subject),
            _ => None,
        }
    }
}

/// What's looked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// As it's compared: in lower case unless capitals count.
    folded: String,
    chars: usize,
    match_case: bool,
    whole_word: bool,
    /// Its first and last characters are a word's: as whole words, it mustn't go on into one.
    starts_word: bool,
    ends_word: bool,
}

/// A find: characters `range` of block `block` ([`QuotePoint`]'s numbers; the subject is a block
/// 0 of its own), and whether the search went on from the other end to get to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub within: FindIn,
    pub block: usize,
    pub range: Range<usize>,
    pub wrapped: bool,
}

/// Why `text` can't be looked for, or put in place of what's found (`empty_ok`: it may be empty,
/// to take the find out): `None` when it can.
pub fn find_text_problem(text: &str, empty_ok: bool) -> Option<&'static str> {
    if text.is_empty() {
        return (!empty_ok).then_some("there's nothing to look for");
    }
    if text.chars().count() > FIND_MAX {
        return Some("it's longer than 255 characters");
    }
    if !text.chars().all(usable) {
        return Some("it's one line of text, without a picture's, a rule's or the signature's mark");
    }
    None
}

/// A character that can be looked for or put in: not a line's end or another control character
/// (a tab is), nor a mark standing for something in the text (private use, a picture's).
fn usable(c: char) -> bool {
    c == '\t' || !(c.is_control() || ('\u{E000}'..='\u{F8FF}').contains(&c) || matches!(c, rich::PICTURE | '\u{2028}' | '\u{2029}'))
}

/// `c` as compared when capitals don't count: its lower case, when that's one character.
fn fold(c: char) -> char {
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(l), None) => l,
        _ => c,
    }
}

/// `text` as compared: each character for one (so places in it are the text's own).
fn folded(text: &str, match_case: bool) -> Cow<'_, str> {
    if match_case { Cow::Borrowed(text) } else { Cow::Owned(text.chars().map(fold).collect()) }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl Finding {
    /// Look for `text`; `match_case`: capitals count; `whole_word`: not inside a longer word.
    pub fn new(text: &str, match_case: bool, whole_word: bool) -> Result<Finding, &'static str> {
        if let Some(why) = find_text_problem(text, false) {
            return Err(why);
        }
        Ok(Finding {
            folded: folded(text, match_case).into_owned(),
            chars: text.chars().count(),
            match_case,
            whole_word,
            starts_word: text.chars().next().is_some_and(is_word),
            ends_word: text.chars().next_back().is_some_and(is_word),
        })
    }

    /// Whether `before` and `after` (the characters around a find, if any) leave it a whole word.
    fn whole(&self, before: Option<char>, after: Option<char>) -> bool {
        !self.whole_word || !((self.starts_word && before.is_some_and(is_word)) || (self.ends_word && after.is_some_and(is_word)))
    }

    /// Whether characters `range` of `text` are a find (not touching `skip`).
    fn at(&self, text: &str, skip: &[Range<usize>], range: &Range<usize>) -> bool {
        if range.end.checked_sub(range.start) != Some(self.chars) || skip.iter().any(|s| s.start < range.end && range.start < s.end) {
            return false;
        }
        let mut chars = text.chars();
        let before = match range.start.checked_sub(1) {
            Some(b) => chars.nth(b),
            None => None,
        };
        if range.start > 0 && before.is_none() {
            return false;
        }
        let piece: String = chars.by_ref().take(self.chars).collect();
        piece.chars().count() == self.chars && folded(&piece, self.match_case) == self.folded && self.whole(before, chars.next())
    }
}

/// The finds of a text, in order, none overlapping another nor touching `skip` (characters that
/// stand for something else there: a table pasted in).
struct Hits<'a> {
    f: &'a Finding,
    hay: Cow<'a, str>,
    skip: &'a [Range<usize>],
    /// Where to look from, in bytes of `hay` and in characters.
    byte: usize,
    at: usize,
}

impl<'a> Hits<'a> {
    fn new(f: &'a Finding, text: &'a str, skip: &'a [Range<usize>]) -> Hits<'a> {
        Hits { f, hay: folded(text, f.match_case), skip, byte: 0, at: 0 }
    }
}

impl Iterator for Hits<'_> {
    type Item = Range<usize>;

    fn next(&mut self) -> Option<Range<usize>> {
        loop {
            let b = self.byte.checked_add(self.hay.get(self.byte..)?.find(self.f.folded.as_str())?)?;
            let start = self.at.checked_add(self.hay.get(self.byte..b)?.chars().count())?;
            let end_b = b.checked_add(self.f.folded.len())?;
            let range = start..start.checked_add(self.f.chars)?;
            let before = self.hay.get(..b).and_then(|h| h.chars().next_back());
            let after = self.hay.get(end_b..).and_then(|h| h.chars().next());
            let clear = !self.skip.iter().any(|s| s.start < range.end && range.start < s.end);
            if clear && self.f.whole(before, after) {
                (self.byte, self.at) = (end_b, range.end);
                return Some(range);
            }
            // Not one: on from its next character.
            let step = self.hay.get(b..).and_then(|h| h.chars().next()).map_or(1, char::len_utf8);
            (self.byte, self.at) = (b.checked_add(step)?, start.checked_add(1)?);
        }
    }
}

/// `text` with `with` in place of each of characters `ranges` (in order, apart, none across a
/// line's end), each taking the look of the first character it replaces: the paragraphs stay as
/// they were. In one pass, however many there are.
fn put(text: &str, styles: &Styles, ranges: &[Range<usize>], with: &str) -> (String, Styles) {
    let mut styles = styles.clone();
    styles.fit(text);
    let n = with.chars().count();
    let mut out = String::with_capacity(text.len());
    let mut ids: Vec<u16> = Vec::with_capacity(styles.chars.len());
    let mut k = 0usize;
    for (i, (ch, id)) in text.chars().zip(styles.chars.iter().copied()).enumerate() {
        match ranges.get(k) {
            Some(r) if i >= r.start && i < r.end => {
                if i == r.start {
                    out.push_str(with);
                    ids.extend(std::iter::repeat_n(id, n));
                }
                if i.saturating_add(1) >= r.end {
                    k += 1;
                }
            }
            _ => {
                out.push(ch);
                ids.push(id);
            }
        }
    }
    styles.chars = ids;
    styles.fit(&out);
    (out, styles)
}

impl Compose {
    /// The text Find looks through as block `block` of `within`, and the characters in it that
    /// are never found (a table's).
    fn find_text(&self, within: FindIn, block: usize) -> Option<(String, Vec<Range<usize>>)> {
        match (within, block.checked_sub(1)) {
            (FindIn::Subject, None) => Some((self.subject.clone(), Vec::new())),
            (FindIn::Subject, Some(_)) => None,
            (FindIn::Body, None) => Some((self.body.clone(), self.table_places().into_iter().map(|(_, r)| r).collect())),
            (FindIn::Body, Some(n)) => {
                let q = self.quote.as_ref().filter(|_| !self.plain)?;
                if q.gone().contains(&n) {
                    return None;
                }
                Some((q.cell(n)?.0, Vec::new()))
            }
        }
    }

    /// The texts Find looks through in `within`, in reading order: each block's number, its text
    /// and the characters in it that are never found.
    fn find_texts(&self, within: FindIn) -> Vec<(usize, String, Vec<Range<usize>>)> {
        let blocks = match within {
            FindIn::Subject => vec![0],
            FindIn::Body => self.selectable_blocks(),
        };
        blocks.into_iter().filter_map(|k| self.find_text(within, k).map(|(text, skip)| (k, text, skip))).collect()
    }

    /// The next find of `f` in `within` from `at` (`back`: the one before it), going on from the
    /// other end when there's none that way: [`Found::wrapped`] then.
    pub fn find(&self, f: &Finding, within: FindIn, at: QuotePoint, back: bool) -> Option<Found> {
        let texts = self.find_texts(within);
        let found = |block: usize, range: Range<usize>, wrapped: bool| Some(Found { within, block, range, wrapped });
        if back {
            for (k, text, skip) in texts.iter().rev().filter(|(k, ..)| *k <= at.block) {
                let before = if *k == at.block { at.at } else { usize::MAX };
                if let Some(r) = Hits::new(f, text, skip).take_while(|r| r.start < before).last() {
                    return found(*k, r, false);
                }
            }
            for (k, text, skip) in texts.iter().rev().filter(|(k, ..)| *k >= at.block) {
                if let Some(r) = Hits::new(f, text, skip).last() {
                    return found(*k, r, true);
                }
            }
        } else {
            for (k, text, skip) in texts.iter().filter(|(k, ..)| *k >= at.block) {
                let from = if *k == at.block { at.at } else { 0 };
                if let Some(r) = Hits::new(f, text, skip).find(|r| r.start >= from) {
                    return found(*k, r, false);
                }
            }
            for (k, text, skip) in texts.iter().filter(|(k, ..)| *k <= at.block) {
                if let Some(r) = Hits::new(f, text, skip).next() {
                    return found(*k, r, true);
                }
            }
        }
        None
    }

    /// Whether characters `range` of block `block` of `within` are a find of `f` (what Replace
    /// replaces when it's selected).
    pub fn is_find(&self, f: &Finding, within: FindIn, block: usize, range: &Range<usize>) -> bool {
        self.find_text(within, block).is_some_and(|(text, skip)| f.at(&text, &skip, range))
    }

    /// Put `with` in place of characters `range` of block `block` of `within` when they're a find
    /// of `f`, with the look of the text it replaces: where the replacement ends (`None`: they
    /// aren't one, and nothing changed). `with` is as [`find_text_problem`] lets it be.
    pub fn replace_find(&mut self, f: &Finding, within: FindIn, block: usize, range: Range<usize>, with: &str) -> Option<QuotePoint> {
        if find_text_problem(with, true).is_some() || !self.is_find(f, within, block, &range) {
            return None;
        }
        let end = range.start.checked_add(with.chars().count())?;
        self.put_in(within, block, &[range], with);
        Some(QuotePoint { block, at: end })
    }

    /// Put `with` in place of every find of `f` in `within`, at most [`REPLACE_ALL_MAX`]: how many,
    /// and whether there were more (left as they were).
    pub fn replace_all(&mut self, f: &Finding, within: FindIn, with: &str) -> (usize, bool) {
        if find_text_problem(with, true).is_some() {
            return (0, false);
        }
        let mut done = 0usize;
        for (k, text, skip) in self.find_texts(within) {
            let mut hits = Hits::new(f, &text, &skip);
            let left = REPLACE_ALL_MAX.saturating_sub(done);
            let ranges: Vec<Range<usize>> = hits.by_ref().take(left).collect();
            let more = ranges.len() == left && hits.next().is_some();
            if !ranges.is_empty() {
                done += ranges.len();
                self.put_in(within, k, &ranges, with);
            }
            if more {
                return (done, true);
            }
        }
        (done, false)
    }

    /// Put `with` in place of characters `ranges` of block `block` of `within`.
    fn put_in(&mut self, within: FindIn, block: usize, ranges: &[Range<usize>], with: &str) {
        match (within, block.checked_sub(1)) {
            (FindIn::Subject, _) => self.subject = put(&self.subject, &Styles::plain(&self.subject), ranges, with).0,
            (FindIn::Body, None) => (self.body, self.styles) = put(&self.body, &self.styles, ranges, with),
            (FindIn::Body, Some(n)) => {
                if let Some((text, styles)) = self.quote.as_ref().and_then(|q| q.cell(n)) {
                    let (text, styles) = put(&text, &styles, ranges, with);
                    self.set_quote_cell(n, text, styles);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
