// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! UI tests: every tab of every module's ribbon fits the window at 1320 and 1100 points, in
//! English and in French (its names longer), as Outlook's ribbon does: the groups on the right
//! drawn compact, then folded into one button each, nothing left out; and drawn the same from one
//! frame to the next once it fits.

use quatrelle_engine::Module;

use super::*;
use crate::RibbonTab;

/// Each module, by the name `view.module` takes.
const MODULES: [(Module, &str); 6] = [
    (Module::Mail, "mail"),
    (Module::Calendar, "calendar"),
    (Module::People, "people"),
    (Module::Tasks, "tasks"),
    (Module::Notes, "notes"),
    (Module::Conversations, "conversations"),
];

/// What doesn't fit: each tab of each module, in each language and at each width, the ribbon
/// drawn until it settles, then once more to see it stays so.
#[test]
fn every_tab_of_every_module_fits_1320_and_1100_points_in_english_and_in_french() {
    let (mut a, dir) = app("ribbon-fit-every-tab");
    let ctx = egui::Context::default();
    let mut unfit: Vec<String> = Vec::new();
    for lang in ["en", "fr"] {
        a.ui.language = lang.into();
        for (module, name) in MODULES {
            a.run("view.module", json!({"name": name}));
            // Conversations are Teams' (signed in, in File › Options): shown as its tests show it.
            if module == Module::Conversations {
                a.session.module = module;
            }
            for &(tab, _) in crate::app::tabs_of(module) {
                // The Search tab is shown while the module is searched.
                if tab == RibbonTab::Search {
                    search(&mut a, module, true);
                }
                for width in [1320.0, 1100.0] {
                    a.ui.tab = tab;
                    let size = egui::vec2(width, 800.0);
                    for _ in 0..4 {
                        frame_sized(&ctx, &mut a, vec![], size);
                    }
                    assert_eq!(a.ui.tab, tab, "{lang}: {module:?} › {tab:?} shown");
                    let f = crate::RibbonGroups::of(&a.ui, module, tab).cloned().unwrap_or_default();
                    if f.overflow > 0.5 {
                        unfit.push(format!("{lang}: {module:?} › {tab:?} at {width}: {:.0} points past the window ({f:?})", f.overflow));
                    }
                    frame_sized(&ctx, &mut a, vec![], size);
                    if !crate::RibbonGroups::of(&a.ui, module, tab).is_some_and(|g| g.draws_as(&f, f.columns.len())) {
                        unfit.push(format!("{lang}: {module:?} › {tab:?} at {width}: not steady"));
                    }
                    // A tab with no group (Conversations' Home) has nothing to fit.
                    if !f.columns.is_empty() && (f.compact_from == 0 || f.folded_from == 0) {
                        unfit.push(format!("{lang}: {module:?} › {tab:?} at {width}: its first group changed ({f:?})"));
                    }
                }
                if tab == RibbonTab::Search {
                    search(&mut a, module, false);
                }
            }
        }
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
    let _ = std::fs::remove_dir_all(dir);
    assert!(unfit.is_empty(), "{}", unfit.join("\n"));
}

/// The module searched (`on`), or its search closed.
fn search(a: &mut MailApp, module: Module, on: bool) {
    let words = if on { "plan" } else { "" };
    match module {
        Module::Mail if on => a.run("search.run", json!({"query": words})),
        Module::Mail => a.run("search.clear", json!({})),
        Module::Calendar => a.ui.cal_search.query = words.into(),
        Module::People => a.ui.people_query = words.into(),
        Module::Tasks => a.ui.tasks.query = words.into(),
        Module::Notes | Module::Conversations => {}
    }
}
