// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Saved views (View › Current view in Mail, the Calendar, People and Tasks): what a module's
//! View tab already sets, kept under a name. Quatrelle offers one view for each way a module
//! already lays itself out (its views can't be deleted, and reset to what they were made with);
//! the person saves their own, at most [`VIEWS_MAX`] a module, each named in at most
//! [`VIEW_NAME_MAX`] characters. The view shown is the one last chosen, and in the Calendar,
//! People and Tasks the one of the arrangement or view picked on the ribbon. Kept in the
//! preferences: a damaged settings file is read for what it holds, never refused, and a view's
//! setting this version doesn't know is skipped as it's applied.

use super::*;

mod looks;
#[cfg(test)]
mod tests;

pub use looks::Look;
use looks::{normal, primary};

/// The longest name a view of the person's own has, in characters.
pub const VIEW_NAME_MAX: usize = 64;
/// The most views of the person's own a module keeps.
pub const VIEWS_MAX: usize = 30;
/// The most settings a saved view keeps: it has seven at most; more is a damaged file.
const SETTINGS_MAX: usize = 32;
/// The longest setting's name, and text, kept.
const SETTING_NAME_MAX: usize = 64;
const SETTING_TEXT_MAX: usize = 256;
/// The most items a setting's list keeps (the columns), each at most [`SETTING_NAME_MAX`] bytes.
const SETTING_ITEMS_MAX: usize = 32;
/// The most modules and task lists whose view shown is remembered.
const CURRENT_MAX: usize = 500;
/// The longest task list id a remembered view is kept for, as the task lists' own settings.
const LIST_ID_MAX: usize = 1024;

/// The modules that have views.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ViewModule {
    Mail,
    Calendar,
    People,
    Tasks,
}

impl ViewModule {
    pub const ALL: [ViewModule; 4] = [ViewModule::Mail, ViewModule::Calendar, ViewModule::People, ViewModule::Tasks];

    /// As the commands and the preferences name it.
    pub fn code(self) -> &'static str {
        match self {
            ViewModule::Mail => "mail",
            ViewModule::Calendar => "calendar",
            ViewModule::People => "people",
            ViewModule::Tasks => "tasks",
        }
    }

    pub fn from_code(code: &str) -> Option<ViewModule> {
        ViewModule::ALL.into_iter().find(|m| m.code().eq_ignore_ascii_case(code.trim()))
    }

    /// The module shown's views, when it has any.
    pub fn of(m: pim::Module) -> Option<ViewModule> {
        match m {
            pim::Module::Mail => Some(ViewModule::Mail),
            pim::Module::Calendar => Some(ViewModule::Calendar),
            pim::Module::People => Some(ViewModule::People),
            pim::Module::Tasks => Some(ViewModule::Tasks),
            pim::Module::Notes | pim::Module::Conversations => None,
        }
    }

    /// Where its view shown is remembered: the module, or each task list.
    fn scope(self, list: &str) -> String {
        match self {
            ViewModule::Tasks => format!("tasks:{list}"),
            m => m.code().to_string(),
        }
    }
}

/// A view of the person's own: its name and what it sets ([`Look`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnView {
    pub name: String,
    #[serde(default)]
    pub settings: Look,
}

/// A view: one of Quatrelle's by its code, or one of the person's by its name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ViewRef {
    Quatrelle(String),
    Own(String),
}

impl ViewRef {
    /// As the commands name it: `{"view": code}` or `{"name": name}`.
    pub fn to_json(&self) -> Value {
        match self {
            ViewRef::Quatrelle(code) => serde_json::json!({ "view": code }),
            ViewRef::Own(name) => serde_json::json!({ "name": name }),
        }
    }

    /// The same view: Quatrelle's by its code, the person's by its name whatever its case.
    pub fn is(&self, other: &ViewRef) -> bool {
        match (self, other) {
            (ViewRef::Quatrelle(a), ViewRef::Quatrelle(b)) => a == b,
            (ViewRef::Own(a), ViewRef::Own(b)) => same_name(a, b),
            _ => false,
        }
    }
}

/// The person's views, by module (its code), and the view each module, and each task list,
/// shows. Read from the settings for what it holds ([`SavedViews::read`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SavedViews {
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub own: BTreeMap<String, Vec<OwnView>>,
    /// By module (`mail`, `calendar`, `people`) or task list (`tasks:<list id>`): in Mail, the
    /// view chosen; elsewhere only one of the person's (Quatrelle's is the arrangement's).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub current: BTreeMap<String, ViewRef>,
}

impl<'de> Deserialize<'de> for SavedViews {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(SavedViews::read(&Value::deserialize(d)?))
    }
}

impl SavedViews {
    pub fn is_empty(&self) -> bool {
        self.own.is_empty() && self.current.is_empty()
    }

    /// The views as saved, whatever the file says: for each module, the views whose name is one
    /// ([`view_name`]), the first of a name, [`VIEWS_MAX`] at most, each with its settings that
    /// are small enough to be one ([`read_look`]); the views shown that name a module (or a task
    /// list) and a view properly. The rest is left out.
    pub fn read(v: &Value) -> SavedViews {
        let mut out = SavedViews::default();
        for m in ViewModule::ALL {
            let items = v.get("own").and_then(|o| o.get(m.code())).and_then(Value::as_array);
            let mut kept: Vec<OwnView> = Vec::new();
            for item in items.into_iter().flatten().take(VIEWS_MAX * 8) {
                let Some(name) = item.get("name").and_then(Value::as_str).and_then(view_name) else { continue };
                if kept.len() >= VIEWS_MAX || kept.iter().any(|k| same_name(&k.name, &name)) {
                    continue;
                }
                kept.push(OwnView { name, settings: item.get("settings").map(read_look).unwrap_or_default() });
            }
            if !kept.is_empty() {
                out.own.insert(m.code().to_string(), kept);
            }
        }
        for (scope, r) in v.get("current").and_then(Value::as_object).into_iter().flatten().take(CURRENT_MAX * 2) {
            if out.current.len() >= CURRENT_MAX || scope_module(scope).is_none() {
                continue;
            }
            let r = match (r.get("quatrelle").and_then(Value::as_str), r.get("own").and_then(Value::as_str)) {
                (Some(code), None) if !code.is_empty() && code.len() <= SETTING_NAME_MAX => ViewRef::Quatrelle(code.to_string()),
                (None, Some(name)) => match view_name(name) {
                    Some(name) => ViewRef::Own(name),
                    None => continue,
                },
                _ => continue,
            };
            out.current.insert(scope.clone(), r);
        }
        out
    }

    /// The person's views of module `m`.
    pub fn own_of(&self, m: ViewModule) -> &[OwnView] {
        self.own.get(m.code()).map_or(&[], Vec::as_slice)
    }

    fn own_view(&self, m: ViewModule, name: &str) -> Option<&OwnView> {
        self.own_of(m).iter().find(|v| same_name(&v.name, name))
    }

    /// `r` is the view `scope` shows; Quatrelle's is forgotten where the arrangement says which
    /// it is. A new task list's makes room by letting the first remembered go.
    fn set_current(&mut self, m: ViewModule, scope: String, r: ViewRef) {
        if primary(m).is_some() && matches!(r, ViewRef::Quatrelle(_)) {
            self.current.remove(&scope);
            return;
        }
        if !self.current.contains_key(&scope) && self.current.len() >= CURRENT_MAX {
            let first = self.current.keys().find(|k| k.starts_with("tasks:")).cloned();
            if let Some(first) = first {
                self.current.remove(&first);
            }
        }
        self.current.insert(scope, r);
    }

    /// Each view shown of module `m` that is the person's view `name`, now `to` (or forgotten).
    fn rename_current(&mut self, m: ViewModule, name: &str, to: Option<&str>) {
        let named = |scope: &str| scope_module(scope) == Some(m);
        for (scope, r) in self.current.iter_mut() {
            if named(scope)
                && let ViewRef::Own(n) = r
                && same_name(n, name)
                && let Some(to) = to
            {
                *n = to.to_string();
            }
        }
        if to.is_none() {
            self.current.retain(|scope, r| !(named(scope) && matches!(r, ViewRef::Own(n) if same_name(n, name))));
        }
    }
}

/// `name` as a view's name: trimmed, 1 to [`VIEW_NAME_MAX`] characters, no control character.
pub fn view_name(name: &str) -> Option<String> {
    let n = name.trim();
    (!n.is_empty() && n.chars().count() <= VIEW_NAME_MAX && !n.chars().any(char::is_control)).then(|| n.to_string())
}

/// Two names of views that are the same whatever their case.
pub fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// The module a remembered view shown is for: `mail`, `calendar`, `people`, `tasks:<list id>`.
fn scope_module(scope: &str) -> Option<ViewModule> {
    match scope.split_once(':') {
        Some(("tasks", list)) if !list.is_empty() && list.len() <= LIST_ID_MAX => Some(ViewModule::Tasks),
        Some(_) => None,
        None => ViewModule::from_code(scope).filter(|m| *m != ViewModule::Tasks && m.code() == scope),
    }
}

/// A view's settings as saved: [`SETTINGS_MAX`] at most, each named in at most
/// [`SETTING_NAME_MAX`] bytes, its value a switch, a number, a short text or a short list of
/// short texts; anything else is left out.
fn read_look(v: &Value) -> Look {
    let small = |v: &Value| match v {
        Value::Null | Value::Bool(_) | Value::Number(_) => true,
        Value::String(s) => s.len() <= SETTING_TEXT_MAX,
        Value::Array(items) => items.len() <= SETTING_ITEMS_MAX && items.iter().all(|x| x.as_str().is_some_and(|s| s.len() <= SETTING_NAME_MAX)),
        Value::Object(_) => false,
    };
    v.as_object()
        .into_iter()
        .flatten()
        .filter(|(k, v)| !k.is_empty() && k.len() <= SETTING_NAME_MAX && small(v))
        .take(SETTINGS_MAX)
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// One of Quatrelle's views: its code (as the commands name it) and its name (a key of the
/// interface's catalogs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuatrelleView {
    pub code: &'static str,
    pub label: &'static str,
}

/// The calendar's arrangements, in the ribbon's order, with their names.
const CALENDAR_VIEWS: [(pim::CalMode, &str); 6] = [
    (pim::CalMode::Day, "Day"),
    (pim::CalMode::WorkWeek, "Work week"),
    (pim::CalMode::Week, "Week"),
    (pim::CalMode::Month, "Month"),
    (pim::CalMode::SevenDays, "Next 7 days"),
    (pim::CalMode::Schedule, "Schedule view"),
];

/// Quatrelle's views of module `m`, in the order Change view lists them; the first is the one
/// shown at first in Mail.
pub fn quatrelle_views(m: ViewModule) -> Vec<QuatrelleView> {
    let v = |code, label| QuatrelleView { code, label };
    match m {
        ViewModule::Mail => vec![v("standard", "Standard"), v("oneLine", "One line"), v("preview", "Preview")],
        ViewModule::Calendar => CALENDAR_VIEWS.iter().map(|(mode, label)| v(mode.code(), label)).collect(),
        ViewModule::People => PeopleView::ALL.iter().map(|p| v(p.code(), p.label())).collect(),
        ViewModule::Tasks => quatrelle_model::pim::tasks::TaskView::ALL.iter().map(|t| v(t.code(), t.label())).collect(),
    }
}

/// A view Change view lists: Quatrelle's (named by its catalog key) or the person's (by its
/// name), with what it sets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewItem {
    pub view: ViewRef,
    pub label: String,
    pub settings: Look,
}

impl Session {
    /// Module `m`'s views: Quatrelle's, then the person's in the order they were made.
    pub fn views_of(&self, m: ViewModule) -> Vec<ViewItem> {
        let mut out: Vec<ViewItem> = quatrelle_views(m)
            .into_iter()
            .map(|q| ViewItem {
                view: ViewRef::Quatrelle(q.code.into()),
                label: q.label.into(),
                settings: looks::quatrelle_look(m, q.code).unwrap_or_default(),
            })
            .collect();
        out.extend(self.prefs.views.own_of(m).iter().map(|v| ViewItem {
            view: ViewRef::Own(v.name.clone()),
            label: v.name.clone(),
            settings: v.settings.clone(),
        }));
        out
    }

    /// What view `r` of module `m` sets, if it is one.
    fn view_look(&self, m: ViewModule, r: &ViewRef) -> Option<Look> {
        match r {
            ViewRef::Quatrelle(code) => looks::quatrelle_look(m, code),
            ViewRef::Own(name) => self.prefs.views.own_view(m, name).map(|v| v.settings.clone()),
        }
    }

    /// The view module `m` shows (Tasks: list `list`'s). In Mail, the one last chosen (at first,
    /// Quatrelle's first). Elsewhere, the person's last chosen while the arrangement (the
    /// Calendar) or the view (People, Tasks) is still its; else Quatrelle's of the arrangement or
    /// view in place, as the ribbon picked it.
    pub fn current_view(&self, m: ViewModule, list: &str) -> ViewRef {
        let stored = self.prefs.views.current.get(&m.scope(list));
        let first = || ViewRef::Quatrelle(quatrelle_views(m).first().map_or("", |q| q.code).to_string());
        let Some(key) = primary(m) else {
            return match stored {
                Some(r) if self.view_look(m, r).is_some() => match r {
                    // Named as it's kept now, whatever case it was remembered in.
                    ViewRef::Own(n) => ViewRef::Own(self.prefs.views.own_view(m, n).map_or_else(|| n.clone(), |v| v.name.clone())),
                    r => r.clone(),
                },
                _ => first(),
            };
        };
        let now = self.look_now(m, list);
        let live = now.get(key);
        if let Some(ViewRef::Own(name)) = stored
            && let Some(v) = self.prefs.views.own_view(m, name)
        {
            let its = v.settings.get(key).and_then(|x| normal(m, key, x));
            if its.is_none() || its.as_ref() == live {
                return ViewRef::Own(v.name.clone());
            }
        }
        match live.and_then(Value::as_str) {
            Some(code) if quatrelle_views(m).iter().any(|q| q.code == code) => ViewRef::Quatrelle(code.to_string()),
            _ => first(),
        }
    }

    /// Whether what module `m` shows (Tasks: list `list`) was changed since its view was saved
    /// (Quatrelle's: since it was made): Reset view puts it back.
    pub fn view_changed(&self, m: ViewModule, list: &str) -> bool {
        let Some(look) = self.view_look(m, &self.current_view(m, list)) else { return false };
        let now = self.look_now(m, list);
        look.iter().any(|(k, v)| normal(m, k, v).is_some_and(|n| now.get(k).is_some_and(|x| *x != n)))
    }

    /// View `r` shown in module `m` (Tasks: list `list`): what it sets is set, those settings
    /// this version doesn't know (or whose value isn't one) skipped, by name.
    pub(crate) fn apply_view(&mut self, m: ViewModule, list: &str, r: &ViewRef) -> Result<Vec<String>, CmdError> {
        let look = self.view_look(m, r).ok_or_else(|| match r {
            ViewRef::Quatrelle(code) => CmdError::Params(format!("Quatrelle has no view `{code}` for {}", m.code())),
            ViewRef::Own(name) => CmdError::Params(format!("you have no view named `{name}` for {}", m.code())),
        })?;
        let skipped = self.set_look(m, list, &look);
        let r = match r {
            ViewRef::Own(n) => ViewRef::Own(self.prefs.views.own_view(m, n).map_or_else(|| n.clone(), |v| v.name.clone())),
            r => r.clone(),
        };
        self.prefs.views.set_current(m, m.scope(list), r);
        Ok(skipped)
    }

    /// What module `m` shows now (Tasks: list `list`) saved as the person's view `name`, which it
    /// then shows; a view of theirs of that name takes it only when `replace` says so.
    pub(crate) fn save_view(&mut self, m: ViewModule, list: &str, name: &str, replace: bool) -> Result<String, CmdError> {
        let name = view_name(name)
            .ok_or_else(|| CmdError::Params(format!("a view's name is 1 to {VIEW_NAME_MAX} characters, without a control character")))?;
        let look = self.look_now(m, list);
        let own = self.prefs.views.own.entry(m.code().to_string()).or_default();
        let full = own.len() >= VIEWS_MAX;
        let kept = match own.iter_mut().find(|v| same_name(&v.name, &name)) {
            Some(_) if !replace => {
                return Err(CmdError::Params(format!("you already have a view named `{name}`: replace it, or choose another name")));
            }
            Some(v) => {
                v.settings = look;
                v.name.clone()
            }
            None if full => {
                return Err(CmdError::Params(format!("a module keeps {VIEWS_MAX} views of your own at most: delete one first")));
            }
            None => {
                own.push(OwnView { name: name.clone(), settings: look });
                name
            }
        };
        self.prefs.views.set_current(m, m.scope(list), ViewRef::Own(kept.clone()));
        Ok(kept)
    }

    /// The person's view `name` of module `m` renamed `to`, wherever it is shown.
    pub(crate) fn rename_view(&mut self, m: ViewModule, name: &str, to: &str) -> Result<String, CmdError> {
        let to = view_name(to)
            .ok_or_else(|| CmdError::Params(format!("a view's name is 1 to {VIEW_NAME_MAX} characters, without a control character")))?;
        let own = self.prefs.views.own.get_mut(m.code()).ok_or_else(|| CmdError::Params(format!("you have no view named `{name}`")))?;
        if own.iter().any(|v| same_name(&v.name, &to) && !same_name(&v.name, name)) {
            return Err(CmdError::Params(format!("you already have a view named `{to}`")));
        }
        let v = own.iter_mut().find(|v| same_name(&v.name, name)).ok_or_else(|| CmdError::Params(format!("you have no view named `{name}`")))?;
        let was = std::mem::replace(&mut v.name, to.clone());
        self.prefs.views.rename_current(m, &was, Some(&to));
        Ok(to)
    }

    /// The person's view `name` of module `m` deleted. Where it was shown, what's set stays as
    /// it is, and Quatrelle's view is the one shown.
    pub(crate) fn delete_view(&mut self, m: ViewModule, name: &str) -> Result<String, CmdError> {
        let own = self.prefs.views.own.get_mut(m.code()).ok_or_else(|| CmdError::Params(format!("you have no view named `{name}`")))?;
        let at = own.iter().position(|v| same_name(&v.name, name)).ok_or_else(|| CmdError::Params(format!("you have no view named `{name}`")))?;
        let gone = own.remove(at);
        if own.is_empty() {
            self.prefs.views.own.remove(m.code());
        }
        self.prefs.views.rename_current(m, &gone.name, None);
        Ok(gone.name)
    }

    /// Module `m`'s view shown (Tasks: list `list`'s) back to what it was saved with; whether
    /// anything changed.
    pub(crate) fn reset_view(&mut self, m: ViewModule, list: &str) -> bool {
        if !self.view_changed(m, list) {
            return false;
        }
        let current = self.current_view(m, list);
        let Some(look) = self.view_look(m, &current) else { return false };
        self.set_look(m, list, &look);
        true
    }
}
