// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Find and Replace in the message being written, as Outlook's message window has them (Format
//! Text › Editing; F4 or Ctrl+F, Ctrl+H): a small box over the message that leaves it to be
//! written in. What's looked for and what goes in its place; Match case and Whole word; Next and
//! Previous, Replace and Replace All, which says how many it replaced. Enter looks for the next,
//! Shift+Enter the one before, Escape closes the box and gives the keyboard back to the message.
//! Each find is selected in the message and brought into view; past the end it goes on from the
//! start and says so; "not found" is said in the box, nothing in the way. It looks in the text
//! and the original under a reply, or in the subject when the cursor is there. Opened with a
//! line of text selected, it looks for that, from there; else for what was looked for last,
//! selected to be typed over. Replace and Replace All are each one step for Ctrl+Z.
//!
//! The finding and replacing are the engine's ([`Compose::find`], for scripts `compose.find`,
//! `compose.replace` and `compose.replaceAll`), done on the message the form draws: what they
//! change is kept for undo here, which the commands can't do.

use std::collections::HashMap;
use std::ops::Range;

use egui::text::CCursor;
use egui::{Key, Modifiers};
use quatrelle_engine::{Compose, FIND_MAX, FindIn, Finding, Found, QuotePoint, Written, find_text_problem};

use super::across;
use super::quote::{cell_box, cell_editor};
use super::*;

/// Frames a find is followed into view, as the text's heights settle.
const REVEAL: u8 = 4;
/// Most replacements in the subject kept to undo.
const SUBJECT_STEPS: usize = 20;

/// What the ribbon's Editing group asks for: the form takes it up (the ribbon doesn't hold the box).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Ask {
    #[default]
    Find,
    Replace,
    SelectAll,
}

fn ask_id() -> egui::Id {
    egui::Id::unique("compose-find-ask")
}

/// The ribbon asks for the box, or for the whole text selected, for the form drawn after it.
pub(crate) fn ask(ctx: &egui::Context, a: Ask) {
    ctx.data_mut(|d| d.insert_temp(ask_id(), a));
}

fn take_ask(ctx: &egui::Context) -> Option<Ask> {
    ctx.data_mut(|d| d.remove_temp::<Ask>(ask_id()))
}

/// The subject's text box of message `compose`.
pub(crate) fn subject_id(compose: u64) -> egui::Id {
    egui::Id::unique(("compose-subject", compose))
}

/// The box's text boxes: what's looked for, and what goes in its place.
pub(crate) fn text_id(compose: u64) -> egui::Id {
    egui::Id::unique(("compose-find-text", compose))
}

pub(crate) fn with_id(compose: u64) -> egui::Id {
    egui::Id::unique(("compose-find-with", compose))
}

/// What the box says under its buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Said {
    FromStart,
    FromEnd,
    NotFound,
    /// So many replaced, and whether there are more left (past the engine's bound).
    Replaced(usize, bool),
}

impl Said {
    pub(crate) fn text(self) -> String {
        let count = |n: usize| widgets::count_text(u64::try_from(n).unwrap_or(u64::MAX));
        match self {
            Said::FromStart => tl!("Continued from the start").to_string(),
            Said::FromEnd => tl!("Continued from the end").to_string(),
            Said::NotFound => tl!("Not found").to_string(),
            Said::Replaced(1, false) => tl!("1 replacement made").to_string(),
            Said::Replaced(n, false) => tf!("{n} replacements made", n = count(n)),
            Said::Replaced(n, true) => tf!("{n} replacements made; more are left: Replace All again", n = count(n)),
        }
    }
}

/// A box of its own to take the keyboard, its words selected or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Text,
    With,
}

/// What waits for a click to be over (a text box lets go of the keyboard at a click elsewhere).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    Field(Field, bool),
    /// The keyboard back to the message, where the find is.
    GiveBack,
    SelectAll,
}

/// What a button or a key of the box asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Do {
    Next,
    Previous,
    Replace,
    ReplaceAll,
    Close,
}

/// One message's box.
#[derive(Default)]
pub(crate) struct FindBox {
    pub(crate) open: bool,
    /// Its Replace part shown (Ctrl+H, the Replace tab).
    pub(crate) replacing: bool,
    pub(crate) text: String,
    pub(crate) with: String,
    pub(crate) match_case: bool,
    pub(crate) whole_word: bool,
    /// Where the keyboard was last in the message: its subject, or its text (the block, as
    /// [`QuotePoint`] numbers them). A search goes from what's selected there.
    pub(crate) within: FindIn,
    pub(crate) block: usize,
    /// What's selected in the subject, as it was last seen with the keyboard or as a find left
    /// it: a one-line box without the keyboard keeps only its cursor.
    subject_sel: Option<Range<usize>>,
    pub(crate) said: Option<Said>,
    pending: Option<Pending>,
    /// The find brought into view (its block and characters), and the frames left doing it.
    reveal: Option<(usize, Range<usize>, u8)>,
    /// One of its text boxes had the keyboard as the last frame ended: Escape is its own then.
    had_keys: bool,
    /// Frames it was drawn since it opened: a window's first is laid out unseen, where its text
    /// boxes can't take the keyboard.
    shown: u8,
    /// The subject before and after each replacement in it: Ctrl+Z there puts it back.
    subject_undo: Vec<(String, String)>,
    subject_redo: Vec<(String, String)>,
}

/// What was looked for last, and put in its place: a box opened anew starts with it.
#[derive(Clone, Default)]
struct Last {
    text: String,
    with: String,
    match_case: bool,
    whole_word: bool,
}

/// The boxes of the messages being written, each its own.
#[derive(Default)]
pub(crate) struct ComposeFinds {
    boxes: HashMap<u64, FindBox>,
    last: Last,
}

impl ComposeFinds {
    #[cfg(test)]
    pub(crate) fn of(&self, compose: u64) -> Option<&FindBox> {
        self.boxes.get(&compose)
    }

    #[cfg(test)]
    pub(crate) fn boxes_mut(&mut self, compose: u64) -> &mut FindBox {
        self.boxes.entry(compose).or_default()
    }

    fn take(&mut self, compose: u64) -> FindBox {
        self.boxes.remove(&compose).unwrap_or_else(|| {
            let l = &self.last;
            FindBox { text: l.text.clone(), with: l.with.clone(), match_case: l.match_case, whole_word: l.whole_word, ..Default::default() }
        })
    }

    fn put(&mut self, compose: u64, b: FindBox) {
        if b.open {
            self.last = Last { text: b.text.clone(), with: b.with.clone(), match_case: b.match_case, whole_word: b.whole_word };
        }
        self.boxes.insert(compose, b);
    }

    /// Those of messages no longer being written go.
    pub(crate) fn keep(&mut self, live: impl Fn(u64) -> bool) {
        self.boxes.retain(|id, _| live(*id));
    }

    /// The characters of message `compose`'s subject the box has selected, lit while its text
    /// box doesn't have the keyboard (it shows its selection only then).
    pub(crate) fn subject_lit(&self, ctx: &egui::Context, compose: u64) -> Option<Range<usize>> {
        let b = self.boxes.get(&compose).filter(|b| b.open && b.within == FindIn::Subject)?;
        if ctx.memory(|m| m.has_focus(subject_id(compose))) {
            return None;
        }
        b.subject_sel.clone().filter(|r| !r.is_empty())
    }
}

/// What's selected in block `block` of `within` of `c` (the cursor when nothing is); in the
/// subject, `subject` (as last seen).
fn selection(c: &Compose, ed: &rich_edit::Editor, eds: &QuoteEditors, within: FindIn, block: usize, subject: Option<&Range<usize>>) -> Range<usize> {
    match (within, block.checked_sub(1)) {
        (FindIn::Subject, _) => subject.cloned().map_or(0..0, |r| r.start.min(c.subject.chars().count())..r.end.min(c.subject.chars().count())),
        (FindIn::Body, None) => ed.sel.clone(),
        (FindIn::Body, Some(n)) => eds.get(&(c.id, n)).map_or(0..0, |e| e.sel.clone()),
    }
}

/// Characters `range` of block `block` of `within`, when they can be looked for (one line, not
/// too long): what a box opened on them looks for.
fn piece(c: &Compose, within: FindIn, block: usize, range: &Range<usize>) -> Option<String> {
    if range.is_empty() || range.len() > FIND_MAX {
        return None;
    }
    let cell;
    let text = match (within, block.checked_sub(1)) {
        (FindIn::Subject, _) => c.subject.as_str(),
        (FindIn::Body, None) => c.body.as_str(),
        (FindIn::Body, Some(n)) => {
            cell = c.quote.as_ref()?.cell(n)?.0;
            cell.as_str()
        }
    };
    let piece: String = text.chars().skip(range.start).take(range.len()).collect();
    (piece.chars().count() == range.len() && find_text_problem(&piece, false).is_none()).then_some(piece)
}

/// Select characters `range` of block `block` of `within` in the message, as a find is: the
/// other blocks let go of theirs.
#[allow(clippy::too_many_arguments)]
fn select(
    st: &mut UiState,
    ctx: &egui::Context,
    c: &Compose,
    ed: &mut rich_edit::Editor,
    eds: &mut QuoteEditors,
    within: FindIn,
    block: usize,
    range: Range<usize>,
) {
    across::let_go(st, c.id);
    if within == FindIn::Subject {
        rich_edit::set_caret(ctx, subject_id(c.id), range.start, range.end);
        return;
    }
    across::clear_others(c, ed, eds, Some(block));
    rich_edit::set_caret(ctx, across::box_of(c, block), range.start, range.end);
    match block.checked_sub(1) {
        None => {
            ed.sel = range;
            st.quote_focus = None;
        }
        Some(n) => {
            eds.entry((c.id, n)).or_insert_with(|| cell_editor(c.id, n)).sel = range;
            st.quote_focus = Some((c.id, n));
        }
    }
}

/// A key pressed with exactly these modifiers (`command`: Ctrl, ⌘ on a Mac), taken so that no
/// text box gets it. Alt+F4 isn't F4.
fn take_key(ui: &Ui, key: Key, command: bool, shift: bool) -> bool {
    ui.input_mut(|i| {
        let is = |e: &egui::Event| {
            matches!(e, egui::Event::Key { key: k, pressed: true, modifiers: m, .. }
                if *k == key && m.command == command && m.shift == shift && !m.alt && (command || !m.ctrl))
        };
        let found = i.events.iter().any(is);
        if found {
            i.events.retain(|e| !is(e));
        }
        found
    })
}

/// No press nor release under way (a text box can be given the keyboard).
fn still(ui: &Ui) -> bool {
    !ui.input(|i| i.pointer.any_pressed() || i.pointer.any_released())
}

/// Before the message's fields are drawn (`area`: where it's drawn): where its keyboard is, what
/// the ribbon and the keys ask (F4, Ctrl+F, Ctrl+H; Ctrl+Z on a subject changed here), then the
/// box over the message, and what it asks done.
#[allow(clippy::too_many_arguments)]
pub(super) fn before(
    st: &mut UiState,
    ui: &mut Ui,
    c: &mut Compose,
    ed: &mut rich_edit::Editor,
    eds: &mut QuoteEditors,
    in_window: bool,
    area: Rect,
) {
    let ctx = ui.ctx().clone();
    let mut b = st.compose_find.take(c.id);
    let focused = ctx.memory(|m| m.focused());
    let subject = subject_id(c.id);
    let block = c.selectable_blocks().into_iter().find(|k| focused == Some(across::box_of(c, *k)));
    if focused == Some(subject) {
        (b.within, b.block) = (FindIn::Subject, 0);
        b.subject_sel = rich_edit::caret(&ctx, subject).map(|(a, h)| a.min(h)..a.max(h));
    } else if let Some(k) = block {
        (b.within, b.block) = (FindIn::Body, k);
    }
    let in_box = focused.is_some_and(|f| f == text_id(c.id) || f == with_id(c.id));
    // The message's keys: in its own window, wherever the keyboard is; in the reading pane, only
    // from its text, its subject or the box (Ctrl+F is Forward there otherwise).
    let in_message = in_window || in_box || focused == Some(subject) || block.is_some();
    let mut asked = take_ask(&ctx);
    if in_message {
        if take_key(ui, Key::H, true, false) {
            asked = Some(Ask::Replace);
        }
        if take_key(ui, Key::F4, false, false) | take_key(ui, Key::F, true, false) {
            asked = asked.or(Some(Ask::Find));
        }
    }
    match asked {
        Some(a @ (Ask::Find | Ask::Replace)) => b.open_on(st, c, ed, eds, a == Ask::Replace),
        Some(Ask::SelectAll) => b.pending = Some(Pending::SelectAll),
        None => {}
    }
    if focused == Some(subject) {
        b.subject_keys(ui, c);
    }
    // The keyboard back to the message, or all of it selected, once a click is over (the box's
    // own text boxes take it as the box is drawn).
    if let Some(p @ (Pending::GiveBack | Pending::SelectAll)) = b.pending {
        if still(ui) {
            b.pending = None;
            b.settle(st, ui, c, ed, eds, p);
        } else {
            ctx.request_repaint();
        }
    }
    if b.open {
        let asks = b.draw(ui, &ctx, c, area, st.tokens);
        for d in asks {
            b.act(st, &ctx, c, ed, eds, d);
        }
    }
    st.compose_find.put(c.id, b);
}

/// In the scroll area, after the text and the original are drawn: the find brought into view.
pub(super) fn reveal(st: &mut UiState, ui: &Ui, c: &Compose, ed: &rich_edit::Editor, eds: &QuoteEditors) {
    let Some(b) = st.compose_find.boxes.get_mut(&c.id) else { return };
    let Some((block, range, left)) = b.reveal.as_mut() else { return };
    let drawn = match block.checked_sub(1) {
        None => ed.drawn.as_ref(),
        Some(n) => eds.get(&(c.id, n)).and_then(|e| e.drawn.as_ref()),
    };
    if let Some(d) = drawn {
        let from = d.galley.pos_from_cursor(CCursor::new(range.start));
        let to = d.galley.pos_from_cursor(CCursor::new(range.end));
        // At once, as a find is shown (an animation is drawn frame after frame).
        ui.scroll_to_rect_animation(from.union(to).translate(d.pos.to_vec2()).expand(16.0), None, egui::style::ScrollAnimation::none());
    }
    *left = left.saturating_sub(1);
    if *left == 0 {
        b.reveal = None;
    }
}

/// `job` (laying out `text`) with characters `range` on `fill`, as a selection shows.
pub(super) fn light(job: &mut egui::text::LayoutJob, text: &str, range: &Range<usize>, fill: Color32) {
    let byte = |at: usize| text.char_indices().nth(at).map_or(text.len(), |(b, _)| b);
    let (s, e) = (byte(range.start), byte(range.end));
    if s >= e {
        return;
    }
    let mut out = Vec::with_capacity(job.sections.len() + 2);
    for sec in std::mem::take(&mut job.sections) {
        let (start, end): (usize, usize) = (sec.byte_range.start.into(), sec.byte_range.end.into());
        let (a, z) = (s.max(start), e.min(end));
        if a >= z {
            out.push(sec);
            continue;
        }
        let lead = if a > start { 0.0 } else { sec.leading_space };
        if a > start {
            out.push(egui::text::LayoutSection { byte_range: start.into()..a.into(), ..sec.clone() });
        }
        let mut format = sec.format.clone();
        format.background = fill;
        out.push(egui::text::LayoutSection { byte_range: a.into()..z.into(), format, leading_space: lead });
        if z < end {
            out.push(egui::text::LayoutSection { byte_range: z.into()..end.into(), leading_space: 0.0, ..sec });
        }
    }
    job.sections = out;
}

impl FindBox {
    /// Open it (`replacing`: on its Replace part), looking for what's selected where the keyboard
    /// is in the message when that's a line of text, else for what it looked for last; either
    /// way its words selected, to be typed over.
    fn open_on(&mut self, st: &UiState, c: &Compose, ed: &rich_edit::Editor, eds: &QuoteEditors, replacing: bool) {
        let sel = selection(c, ed, eds, self.within, self.block, self.subject_sel.as_ref());
        if !across::spans(st, c.id)
            && let Some(p) = piece(c, self.within, self.block, &sel)
        {
            self.text = p;
        }
        self.open = true;
        self.replacing = replacing;
        self.said = None;
        self.pending = Some(Pending::Field(Field::Text, true));
    }

    /// [`select`], the subject's selection kept here.
    #[allow(clippy::too_many_arguments)]
    fn select(
        &mut self,
        st: &mut UiState,
        ctx: &egui::Context,
        c: &Compose,
        ed: &mut rich_edit::Editor,
        eds: &mut QuoteEditors,
        within: FindIn,
        block: usize,
        range: Range<usize>,
    ) {
        if within == FindIn::Subject {
            self.subject_sel = Some(range.clone());
        }
        select(st, ctx, c, ed, eds, within, block, range);
    }

    fn finding(&self) -> Option<Finding> {
        Finding::new(&self.text, self.match_case, self.whole_word).ok()
    }

    /// What waited for a click to be over.
    fn settle(&mut self, st: &mut UiState, ui: &Ui, c: &Compose, ed: &mut rich_edit::Editor, eds: &mut QuoteEditors, p: Pending) {
        let ctx = ui.ctx();
        match p {
            Pending::Field(..) => {}
            Pending::SelectAll => {
                if !across::select_all(st, ui, c) {
                    let n = c.body.chars().count();
                    ed.refocus = Some(0..n);
                    st.quote_focus = None;
                }
            }
            Pending::GiveBack => match (self.within, self.block.checked_sub(1)) {
                (FindIn::Subject, _) => {
                    ctx.memory_mut(|m| m.request_focus(subject_id(c.id)));
                    if let Some(r) = &self.subject_sel {
                        rich_edit::set_caret(ctx, subject_id(c.id), r.start, r.end);
                    }
                }
                (FindIn::Body, None) => ed.refocus = Some(ed.sel.clone()),
                (FindIn::Body, Some(n)) => {
                    ctx.memory_mut(|m| m.request_focus(cell_box(c.id, n)));
                    if let Some(e) = eds.get(&(c.id, n)) {
                        rich_edit::set_caret(ctx, cell_box(c.id, n), e.sel.start, e.sel.end);
                    }
                }
            },
        }
    }

    /// Ctrl+Z and Ctrl+Y in the subject, while it's as a replacement left it (or as it was).
    fn subject_keys(&mut self, ui: &Ui, c: &mut Compose) {
        let mac = cfg!(target_os = "macos");
        if self.subject_undo.last().is_some_and(|(_, after)| *after == c.subject) && take_key(ui, Key::Z, true, false) {
            if let Some((before, after)) = self.subject_undo.pop() {
                c.subject = before.clone();
                self.subject_redo.push((before, after));
            }
        } else if self.subject_redo.last().is_some_and(|(before, _)| *before == c.subject)
            && (take_key(ui, Key::Y, true, false) || (mac && take_key(ui, Key::Z, true, true)))
            && let Some((before, after)) = self.subject_redo.pop()
        {
            c.subject = after.clone();
            self.subject_undo.push((before, after));
        }
    }

    /// The box, over the message: what its buttons and keys ask for.
    fn draw(&mut self, ui: &Ui, ctx: &egui::Context, c: &Compose, area: Rect, t: Tokens) -> Vec<Do> {
        let mut asks = Vec::new();
        let (text, with) = (text_id(c.id), with_id(c.id));
        if self.had_keys && ui.input(|i| i.key_pressed(Key::Escape)) {
            ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
            self.had_keys = false;
            return vec![Do::Close];
        }
        // Enter and Shift+Enter in its text boxes look for the next and the one before (taken
        // before the boxes, which would let go of the keyboard).
        if ctx.memory(|m| m.has_focus(text) || m.has_focus(with)) {
            if take_key(ui, Key::Enter, false, true) {
                asks.push(Do::Previous);
            } else if take_key(ui, Key::Enter, false, false) {
                asks.push(Do::Next);
            }
        }
        let ready = self.shown > 0 && still(ui);
        if matches!(self.pending, Some(Pending::Field(..))) && !ready {
            ctx.request_repaint();
        }
        if let Some(Pending::Field(field, all)) = self.pending
            && ready
        {
            self.pending = None;
            let (id, words) = if field == Field::With { (with, &self.with) } else { (text, &self.text) };
            ctx.memory_mut(|m| m.request_focus(id));
            let n = words.chars().count();
            rich_edit::set_caret(ctx, id, if all { 0 } else { n }, n);
        }
        let mut open = true;
        let before = (self.text.clone(), self.match_case, self.whole_word);
        egui::Window::new(tl!("Find and Replace"))
            .id(egui::Id::unique(("compose-find-box", c.id)))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(340.0)
            .default_pos(area.right_top() + vec2(-16.0, 12.0))
            .pivot(egui::Align2::RIGHT_TOP)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.selectable_label(!self.replacing, tl!("Find")).clicked() {
                        self.replacing = false;
                        self.pending = Some(Pending::Field(Field::Text, false));
                    }
                    if ui.selectable_label(self.replacing, tl!("Replace")).clicked() {
                        self.replacing = true;
                        self.pending = Some(Pending::Field(Field::With, true));
                    }
                });
                ui.add_space(4.0);
                egui::Grid::new(("compose-find-fields", c.id)).num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
                    ui.label(RichText::new(tl!("Look for")).color(t.dim));
                    ui.add(egui::TextEdit::singleline(&mut self.text).id(text).desired_width(230.0).char_limit(FIND_MAX));
                    ui.end_row();
                    if self.replacing {
                        ui.label(RichText::new(tl!("Replace with")).color(t.dim));
                        ui.add(egui::TextEdit::singleline(&mut self.with).id(with).desired_width(230.0).char_limit(FIND_MAX));
                        ui.end_row();
                    }
                });
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    let a = ui.checkbox(&mut self.match_case, tl!("Match case"));
                    let b = ui.checkbox(&mut self.whole_word, tl!("Whole word"));
                    if a.clicked() || b.clicked() {
                        self.pending = Some(Pending::Field(Field::Text, false));
                    }
                });
                ui.add_space(6.0);
                let can = !self.text.is_empty();
                ui.horizontal(|ui| {
                    let mut button = |ui: &mut Ui, label: &str, on: bool, d: Do| {
                        if ui.add_enabled(on, egui::Button::new(tl!(label))).clicked() {
                            asks.push(d);
                        }
                    };
                    button(ui, "Previous", can, Do::Previous);
                    button(ui, "Next", can, Do::Next);
                    if self.replacing {
                        button(ui, "Replace", can && !c.sending, Do::Replace);
                        button(ui, "Replace All", can && !c.sending, Do::ReplaceAll);
                    }
                });
                if let Some(said) = self.said {
                    ui.add_space(4.0);
                    let colour = if said == Said::NotFound { t.danger } else { t.dim };
                    ui.label(RichText::new(said.text()).color(colour).small());
                }
            });
        if (self.text.clone(), self.match_case, self.whole_word) != before {
            self.said = None;
        }
        if !open {
            asks.push(Do::Close);
        }
        self.had_keys = ctx.memory(|m| m.has_focus(text) || m.has_focus(with));
        self.shown = self.shown.saturating_add(1);
        asks
    }

    /// What the box asked for, done to the message.
    fn act(&mut self, st: &mut UiState, ctx: &egui::Context, c: &mut Compose, ed: &mut rich_edit::Editor, eds: &mut QuoteEditors, d: Do) {
        match d {
            Do::Next | Do::Previous => {
                self.step(st, ctx, c, ed, eds, d == Do::Previous);
            }
            Do::Replace => self.replace(st, ctx, c, ed, eds),
            Do::ReplaceAll => self.replace_all(st, ctx, c, ed, eds),
            Do::Close => {
                self.open = false;
                self.shown = 0;
                self.reveal = None;
                self.pending = Some(Pending::GiveBack);
                return;
            }
        }
        // The keyboard back in its text box, for what's looked for next.
        if self.pending.is_none() {
            self.pending = Some(Pending::Field(Field::Text, false));
        }
    }

    /// The next find from what's selected in the message (`back`: the one before), selected.
    fn step(&mut self, st: &mut UiState, ctx: &egui::Context, c: &Compose, ed: &mut rich_edit::Editor, eds: &mut QuoteEditors, back: bool) {
        let Some(f) = self.finding() else {
            self.said = (!self.text.is_empty()).then_some(Said::NotFound);
            return;
        };
        let sel = selection(c, ed, eds, self.within, self.block, self.subject_sel.as_ref());
        let from = QuotePoint { block: self.block, at: if back { sel.start } else { sel.end } };
        let Some(found) = c.find(&f, self.within, from, back) else {
            self.said = Some(Said::NotFound);
            return;
        };
        self.said = found.wrapped.then_some(if back { Said::FromEnd } else { Said::FromStart });
        self.show(st, ctx, c, ed, eds, &found);
    }

    fn show(&mut self, st: &mut UiState, ctx: &egui::Context, c: &Compose, ed: &mut rich_edit::Editor, eds: &mut QuoteEditors, f: &Found) {
        (self.within, self.block) = (f.within, f.block);
        self.select(st, ctx, c, ed, eds, f.within, f.block, f.range.clone());
        self.reveal = (f.within == FindIn::Body).then(|| (f.block, f.range.clone(), REVEAL));
    }

    /// What's selected replaced when it's a find, then the next one found.
    fn replace(&mut self, st: &mut UiState, ctx: &egui::Context, c: &mut Compose, ed: &mut rich_edit::Editor, eds: &mut QuoteEditors) {
        let Some(f) = self.finding() else { return };
        let sel = selection(c, ed, eds, self.within, self.block, self.subject_sel.as_ref());
        let before = (self.within == FindIn::Body && c.is_find(&f, self.within, self.block, &sel)).then(|| c.written());
        let subject = c.subject.clone();
        if let Some(end) = c.replace_find(&f, self.within, self.block, sel, &self.with) {
            self.remember(st, c, before, subject, end);
            self.select(st, ctx, c, ed, eds, self.within, end.block, end.at..end.at);
        }
        self.step(st, ctx, c, ed, eds, false);
    }

    /// Every find replaced, as one step to undo; how many said.
    fn replace_all(&mut self, st: &mut UiState, ctx: &egui::Context, c: &mut Compose, ed: &mut rich_edit::Editor, eds: &mut QuoteEditors) {
        let Some(f) = self.finding() else { return };
        let before = (self.within == FindIn::Body).then(|| c.written());
        let subject = c.subject.clone();
        let sel = selection(c, ed, eds, self.within, self.block, self.subject_sel.as_ref());
        let (n, more) = c.replace_all(&f, self.within, &self.with);
        self.said = Some(if n == 0 { Said::NotFound } else { Said::Replaced(n, more) });
        if n == 0 {
            return;
        }
        let len = match (self.within, self.block.checked_sub(1)) {
            (FindIn::Subject, _) => c.subject.chars().count(),
            (FindIn::Body, None) => c.body.chars().count(),
            (FindIn::Body, Some(k)) => c.quote.as_ref().and_then(|q| q.cell(k)).map_or(0, |(t, _)| t.chars().count()),
        };
        let at = QuotePoint { block: self.block, at: sel.start.min(len) };
        self.remember(st, c, before, subject, at);
        // The text under the selection changed: the cursor where it started.
        self.select(st, ctx, c, ed, eds, self.within, at.block, at.at..at.at);
        self.reveal = None;
    }

    /// A replacement kept as one step to undo: the message's (`before`, Ctrl+Z in its text) or
    /// the subject's (as it was, `subject`).
    fn remember(&mut self, st: &mut UiState, c: &Compose, before: Option<Written>, subject: String, at: QuotePoint) {
        match (self.within, before) {
            (FindIn::Subject, _) => {
                self.subject_undo.push((subject, c.subject.clone()));
                if self.subject_undo.len() > SUBJECT_STEPS {
                    self.subject_undo.remove(0);
                }
                self.subject_redo.clear();
            }
            (FindIn::Body, Some(before)) => across::remember(st, c, before, at),
            (FindIn::Body, None) => {}
        }
    }
}
