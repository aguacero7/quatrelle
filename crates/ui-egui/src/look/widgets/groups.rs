// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! The ribbon's groups (New, Delete, Respond…), as Outlook's: their large buttons, and how they
//! fit the window — the last ones drawn compact, their buttons small and stacked
//! ([`GroupFit`]).

use super::*;

/// How tall the ribbon's buttons are (a group's name goes under them).
pub const RIBBON_BUTTON_H: f32 = 68.0;
/// The space for a group's name under its buttons.
pub(super) const GROUP_NAME_H: f32 = 16.0;
/// A compact group's rows: three small buttons stacked in the height of a large one.
pub(super) const SMALL_H: f32 = 22.0;
/// Between a compact group's columns.
pub(super) const COLUMN_GAP: f32 = 4.0;
/// Items stacked in a compact group's column.
pub(super) const ROWS: usize = 3;
/// What a group's end takes beyond its buttons: the row's spacing, the line, and the space
/// either side of it ([`Groups::end`]).
pub(super) const GROUP_SEP: f32 = 11.0;

/// How the ribbon's groups fit the window: from `compact_from` on, each group is drawn compact
/// — its buttons small, stacked three to a column — as Outlook's ribbon shrinks its groups
/// from the right when the window is too narrow for the large ones. Measured in one frame
/// (every item's width drawn either way) for the next: [`GroupFit::fit`].
#[derive(Clone, Debug, Default)]
pub struct GroupFit {
    pub active: bool,
    /// Groups from this index on are compact (the first never is: New mail stays large).
    pub compact_from: usize,
    /// Each compact group's column widths, from the frame before (by group index).
    pub columns: Vec<Vec<f32>>,
    /// Measured this frame, per group: its width drawn large, drawn compact, and its columns
    /// when compact.
    pub groups: Vec<(f32, f32, Vec<f32>)>,
    /// Where the first group starts, and how far right the last one reached.
    pub origin: f32,
    pub right: f32,
    /// The group being drawn: its index, and its items so far (width drawn large, drawn
    /// compact; `true` for a menu arrow, which joins the item before it when compact).
    group: usize,
    items: Vec<(f32, f32, bool)>,
    /// What the group's stacks of small buttons take ([`small_stack`]): the same drawn large or
    /// compact, as they stay where they are.
    pub(super) fixed: f32,
    /// When it's drawn compact: its rect and column widths.
    compact: Option<(egui::Rect, Vec<f32>)>,
}

impl GroupFit {
    /// The fit a ribbon is drawn with: the groups compact from `compact_from` on, with the
    /// columns measured the frame before.
    pub fn start(compact_from: usize, columns: Vec<Vec<f32>>) -> GroupFit {
        GroupFit { active: true, compact_from, columns, ..Default::default() }
    }

    /// The items as stacked: the compact width of each column, menu arrows joined to their item.
    fn columns_of(items: &[(f32, f32, bool)]) -> Vec<f32> {
        let mut stacked: Vec<f32> = Vec::new();
        for &(_, compact, arrow) in items {
            match (arrow, stacked.last_mut()) {
                (true, Some(prev)) => *prev += compact,
                (true, None) => {}
                (false, _) => stacked.push(compact),
            }
        }
        stacked.chunks(ROWS).map(|c| c.iter().copied().fold(0.0, f32::max)).collect()
    }

    /// A group's width drawn large and drawn compact (its name under it can widen either; its
    /// stacks of small buttons, `fixed`, take the same either way).
    fn widths(items: &[(f32, f32, bool)], fixed: f32, name_w: f32) -> (f32, f32, Vec<f32>) {
        let spacing = 2.0;
        let large: f32 = items.iter().map(|i| i.0 + spacing).sum::<f32>() + fixed;
        let columns = Self::columns_of(items);
        let compact = columns.iter().sum::<f32>() + COLUMN_GAP * columns.len().saturating_sub(1) as f32 + spacing + fixed;
        (large.max(name_w + 8.0), compact.max(name_w + 8.0), columns)
    }

    /// The first group to draw compact so that the ribbon fits `room_right`: from the end, as
    /// few as it takes; all of them when even that is too wide (the row then scrolls).
    pub fn fit(&self, room_right: f32) -> usize {
        let n = self.groups.len();
        let room = room_right - self.origin - 4.0;
        let mut width: f32 = self.groups.iter().map(|g| g.0).sum::<f32>() + GROUP_SEP * n.saturating_sub(1) as f32;
        let mut from = n;
        while width > room && from > 1 {
            from -= 1;
            if let Some(g) = self.groups.get(from) {
                width -= g.0 - g.1;
            }
        }
        from
    }
}

pub fn group_fit_id() -> egui::Id {
    egui::Id::unique("group-fit")
}

/// A ribbon item's measure as it's drawn (`large`: a large button's width; `compact`: a small
/// one's; `arrow`: a menu arrow, drawn beside the item before it when compact). Its rect when
/// the group is drawn compact.
pub(super) fn group_item(ui: &Ui, large: f32, compact: f32, arrow: bool) -> Option<egui::Rect> {
    ui.ctx().data_mut(|d| {
        let f = d.get_temp_mut_or_default::<GroupFit>(group_fit_id());
        if !f.active {
            return None;
        }
        f.items.push((large, compact, arrow));
        let (rect, cols) = f.compact.as_ref()?;
        // Where it goes: the arrow at the right of the item before it; the item in its column.
        let stacked: Vec<&(f32, f32, bool)> = f.items.iter().filter(|i| !i.2).collect();
        let k = stacked.len().checked_sub(1)?;
        let (c, r) = (k / ROWS, k % ROWS);
        let w = *cols.get(c)?;
        let x = rect.left() + cols.iter().take(c).sum::<f32>() + COLUMN_GAP * c as f32;
        let y = rect.top() + (SMALL_H + 1.0) * r as f32;
        let row = egui::Rect::from_min_size(egui::pos2(x, y), vec2(w, SMALL_H));
        Some(if arrow { egui::Rect::from_min_size(egui::pos2(row.right() - compact, y), vec2(compact, SMALL_H)) } else { row })
    })
}

/// A small button in a compact group: its icon and name on one line, in the row it was given.
pub(super) fn small(ui: &mut Ui, icon: Icon, galley: std::sync::Arc<egui::Galley>, t: &Tokens, kind: Big, rect: egui::Rect) -> Response {
    let enabled = kind != Big::Off;
    let id = ui.scope_id().with(("ribbon-small", rect.min.x as i32, rect.min.y as i32));
    let resp = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
    named(ui, &resp, galley.text(), enabled, (kind == Big::On).then_some(true));
    let pressed = enabled && resp.is_pointer_button_down_on();
    if kind == Big::On {
        ui.painter().rect(rect, 4.0, t.accent_soft, Stroke::new(1.0, t.accent.gamma_multiply(0.5)), egui::StrokeKind::Inside);
    } else if enabled && (resp.hovered() || pressed) {
        ui.painter().rect_filled(rect, 4.0, if pressed { t.accent_soft } else { t.hover });
    }
    let icon_color = match kind {
        Big::Off => t.faint,
        Big::Accent => t.accent,
        _ => t.text,
    };
    icons::paint(ui.painter(), egui::Rect::from_min_size(rect.min + vec2(4.0, 3.0), vec2(16.0, 16.0)), icon, icon_color);
    let text = if enabled { t.text } else { t.quiet_text() };
    ui.painter().galley_with_override_text_color(rect.min + vec2(24.0, (SMALL_H - galley.size().y) / 2.0), galley, text);
    resp
}

/// A ribbon button as Outlook's: a large icon with its name under it (on two lines when long),
/// greyed out when it can't be used.
pub fn big_button(ui: &mut Ui, icon: Icon, label: &str, t: &Tokens, enabled: bool) -> Response {
    big(ui, icon, label, t, if enabled { Big::Plain } else { Big::Off })
}

/// A ribbon button that stays lit while it's on.
pub fn big_toggle(ui: &mut Ui, icon: Icon, label: &str, t: &Tokens, on: bool) -> Response {
    big(ui, icon, label, t, if on { Big::On } else { Big::Plain })
}

/// The ribbon's first button (New mail, New event…): its icon in the app colour.
pub fn big_accent(ui: &mut Ui, icon: Icon, label: &str, t: &Tokens, enabled: bool) -> Response {
    big(ui, icon, label, t, if enabled { Big::Accent } else { Big::Off })
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Big {
    Plain,
    On,
    Accent,
    Off,
}

pub(super) fn big(ui: &mut Ui, icon: Icon, label: &str, t: &Tokens, kind: Big) -> Response {
    let label = tl!(label);
    let enabled = kind != Big::Off;
    let text = if enabled { t.text } else { t.quiet_text() };
    // Long names break between words onto a second line, as Outlook's do.
    let mut galley = ui.painter().layout(label.to_string(), theme::regular(12.5), text, 76.0);
    // Two lines at most: a longer name makes the button wider instead.
    if galley.rows.len() > 2 {
        galley = ui.painter().layout(label.to_string(), theme::regular(12.5), text, 128.0);
    }
    let w = (galley.size().x + 14.0).max(46.0);
    // In a group drawn compact (the window too narrow for the large buttons): small, stacked.
    let line = ui.painter().layout_no_wrap(label.to_string(), theme::regular(12.5), text);
    if let Some(rect) = group_item(ui, w, line.size().x + 30.0, false) {
        return small(ui, icon, line, t, kind, rect);
    }
    let (rect, resp) = ui.allocate_exact_size(vec2(w, RIBBON_BUTTON_H), if enabled { Sense::click() } else { Sense::hover() });
    named(ui, &resp, label, enabled, (kind == Big::On).then_some(true));
    let pressed = enabled && resp.is_pointer_button_down_on();
    if kind == Big::On {
        ui.painter().rect(rect, 4.0, t.accent_soft, Stroke::new(1.0, t.accent.gamma_multiply(0.5)), egui::StrokeKind::Inside);
    } else if enabled && (resp.hovered() || pressed) {
        ui.painter().rect_filled(rect, 4.0, if pressed { t.accent_soft } else { t.hover });
    }
    let ir = egui::Rect::from_center_size(egui::pos2(rect.center().x, rect.min.y + 18.0), vec2(26.0, 26.0));
    let icon_color = match kind {
        Big::Off => t.faint,
        Big::Accent => t.accent,
        _ => t.text,
    };
    icons::paint(ui.painter(), ir, icon, icon_color);
    let at = egui::pos2(rect.center().x - galley.size().x / 2.0, rect.min.y + 35.0);
    ui.painter().galley_with_override_text_color(at, galley, text);
    resp
}

/// The ▾ beside a ribbon button, for its menu of more choices: as tall as the button, the
/// arrow level with its name.
pub fn big_more(ui: &mut Ui, tip: &str, t: &Tokens) -> Response {
    // Compact: at the right of the small button before it.
    if let Some(rect) = group_item(ui, 16.0, 14.0, true) {
        let id = ui.scope_id().with(("ribbon-small-more", rect.min.x as i32, rect.min.y as i32));
        let resp = ui.interact(rect, id, Sense::click());
        named(ui, &resp, tl!(tip), true, None);
        if resp.hovered() {
            ui.painter().rect_filled(rect, 4.0, t.hover);
        }
        icons::paint(ui.painter(), icons::centered(rect, 10.0), Icon::ChevronDown, if resp.hovered() { t.text } else { t.dim });
        return resp.on_hover_text(tl!(tip));
    }
    let (rect, resp) = ui.allocate_exact_size(vec2(16.0, RIBBON_BUTTON_H), Sense::click());
    named(ui, &resp, tl!(tip), true, None);
    if resp.hovered() {
        ui.painter().rect_filled(rect, 4.0, t.hover);
    }
    let ir = egui::Rect::from_center_size(egui::pos2(rect.center().x, rect.min.y + 42.0), vec2(12.0, 12.0));
    icons::paint(ui.painter(), ir, Icon::ChevronDown, if resp.hovered() { t.text } else { t.dim });
    resp.on_hover_text(tl!(tip))
}

/// The ribbon's groups, laid out left to right: each ends with its name centred under its buttons
/// and a line after it, as Outlook's ribbon names its groups (New, Delete, Respond…). A group
/// the window has no room for is drawn compact ([`GroupFit`]).
pub struct Groups {
    start: f32,
    top: f32,
    index: usize,
}

impl Groups {
    /// Start the first group where the ribbon's row starts.
    pub fn new(ui: &mut Ui) -> Groups {
        let mut g = Groups { start: ui.cursor().min.x, top: ui.cursor().min.y, index: 0 };
        ui.ctx().data_mut(|d| {
            let f = d.get_temp_mut_or_default::<GroupFit>(group_fit_id());
            f.origin = g.start;
        });
        g.begin(ui);
        g
    }

    /// End the group begun last, named `name`, and start the next one after a line.
    pub fn end(&mut self, ui: &mut Ui, t: &Tokens, name: &str) {
        self.name(ui, t, name);
        ui.add_space(3.0);
        let (r, _) = ui.allocate_exact_size(vec2(1.0, RIBBON_BUTTON_H + GROUP_NAME_H - 6.0), Sense::hover());
        ui.painter().rect_filled(r, 0.0, t.border);
        ui.add_space(3.0);
        self.start = ui.cursor().min.x;
        self.index += 1;
        self.begin(ui);
    }

    /// End the last group, named `name`.
    pub fn last(&mut self, ui: &mut Ui, t: &Tokens, name: &str) {
        self.name(ui, t, name);
    }

    /// Begin a group: compact when the fit says so and its columns are known from the frame
    /// before (its whole rect taken now, its buttons placed in it as they come); large
    /// otherwise.
    fn begin(&mut self, ui: &mut Ui) {
        let columns = ui.ctx().data_mut(|d| {
            let f = d.get_temp_mut_or_default::<GroupFit>(group_fit_id());
            f.group = self.index;
            f.items.clear();
            f.fixed = 0.0;
            f.compact = None;
            (f.active && self.index >= f.compact_from.max(1)).then(|| f.columns.get(self.index).cloned()).flatten().filter(|c| !c.is_empty())
        });
        if let Some(cols) = columns {
            let w = cols.iter().sum::<f32>() + COLUMN_GAP * cols.len().saturating_sub(1) as f32;
            let (rect, _) = ui.allocate_exact_size(vec2(w, RIBBON_BUTTON_H), Sense::hover());
            ui.ctx().data_mut(|d| d.get_temp_mut_or_default::<GroupFit>(group_fit_id()).compact = Some((rect, cols)));
        }
    }

    fn name(&mut self, ui: &mut Ui, t: &Tokens, name: &str) {
        let galley = ui.painter().layout_no_wrap(tl!(name).to_string(), theme::regular(11.5), t.dim);
        let name_w = galley.size().x;
        // A name wider than its buttons widens the group.
        let span = ui.cursor().min.x - self.start;
        if span < galley.size().x + 8.0 {
            ui.add_space(galley.size().x + 8.0 - span);
        }
        let right = ui.cursor().min.x;
        let at = egui::pos2((self.start + right - galley.size().x) / 2.0, self.top + RIBBON_BUTTON_H + 2.0);
        ui.painter().galley_with_override_text_color(at, galley, t.dim);
        // Keep the row tall enough for the names.
        ui.allocate_exact_size(vec2(0.0, RIBBON_BUTTON_H + GROUP_NAME_H), Sense::hover());
        // The group's measure, for the fit.
        ui.ctx().data_mut(|d| {
            let f = d.get_temp_mut_or_default::<GroupFit>(group_fit_id());
            if f.active {
                let (large, compact, columns) = GroupFit::widths(&f.items, f.fixed, name_w);
                f.groups.push((large, compact, columns));
                f.right = f.right.max(right);
            }
        });
    }
}

/// Small ribbon items stacked in a column (up to three), as Outlook stacks its small buttons.
pub fn stack(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(vec2(0.0, RIBBON_BUTTON_H), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.spacing_mut().interact_size.y = 19.0;
        // The column is as wide as its widest line: a label never wraps in it (from a width of
        // nothing, it would go one letter a line).
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        add(ui);
    });
}

/// How a ribbon tab's groups fit the window, from the frame before ([`GroupFit`]).
#[derive(Clone, Debug, PartialEq)]
pub struct RibbonGroups {
    /// Groups from this one on are drawn compact (`usize::MAX`: not known yet, all large).
    pub compact_from: usize,
    /// Each group's column widths when compact.
    pub columns: Vec<Vec<f32>>,
    /// How far past the window's right edge the last group reached in that frame (at most
    /// zero when the ribbon fits).
    pub overflow: f32,
}

impl Default for RibbonGroups {
    /// Not measured yet: every group large.
    fn default() -> Self {
        RibbonGroups { compact_from: usize::MAX, columns: Vec::new(), overflow: 0.0 }
    }
}

impl RibbonGroups {
    /// The fit of a tab drawn this frame, as the tests look at it.
    pub fn of(ui: &crate::UiState, module: quatrelle_engine::Module, tab: crate::RibbonTab) -> Option<&RibbonGroups> {
        ui.ribbon_groups.get(&format!("{module:?}/{tab:?}"))
    }
}
