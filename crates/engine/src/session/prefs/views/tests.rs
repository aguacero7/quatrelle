// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Saved views read from the settings file: whatever it holds, never refused; what isn't a view
//! is left out, and the rest kept as it was.

use super::*;
use serde_json::json;

/// A name is 1 to 64 characters, trimmed, without a control character; two names in another case
/// are the same.
#[test]
fn names_are_bounded() {
    assert_eq!(view_name("  Mine  ").as_deref(), Some("Mine"));
    assert_eq!(view_name(&"é".repeat(VIEW_NAME_MAX)).map(|n| n.chars().count()), Some(VIEW_NAME_MAX));
    for bad in ["", "   ", "a\nb", "tab\there", "\u{7}"] {
        assert_eq!(view_name(bad), None, "{bad:?}");
    }
    assert_eq!(view_name(&"x".repeat(VIEW_NAME_MAX + 1)), None);
    assert!(same_name("Ma Vue", "ma vue") && !same_name("Ma vue", "Ta vue"));
}

/// A damaged file: lists that aren't, views without a name or a name too long, the same name
/// twice, more than 30, settings that are objects or long texts, views shown for nothing known,
/// Quatrelle's views changed for nothing known, nothing at all or too many. What's a view is
/// kept, the rest left out; reading never fails.
#[test]
fn a_damaged_file_keeps_what_is_a_view() {
    let many: Vec<Value> = (0..200).map(|i| json!({"name": format!("V{i}"), "settings": {"arrange": "from"}})).collect();
    let saved = json!({
        "own": {
            "mail": [
                {"name": "Mine", "settings": {"arrange": "from", "reverse": true, "fromLater": {"a": 1}, "long": "x".repeat(5000), "columns": ["size", 3]}},
                {"name": "mine", "settings": {}},
                {"name": "x".repeat(65)},
                {"settings": {"arrange": "to"}},
                "a view?",
                {"name": "No settings"}
            ],
            "calendar": "not a list",
            "people": many,
            "notes": [{"name": "Not a module with views"}]
        },
        "current": {
            "mail": {"own": "Mine"},
            "calendar": {"quatrelle": "week", "own": "both"},
            "tasks:todo": {"own": "Planning"},
            "tasks:": {"own": "No list"},
            "notes": {"own": "Nothing"},
            "people": "a name",
            "MAIL": {"own": "Mine"}
        },
        "changed": {
            "mail": {"oneLine": {"arrange": "from", "fromLater": {"a": 1}}, "": {"arrange": "to"}, "standard": {}, "preview": "x"},
            "tasks:todo": (0..40).map(|i| (format!("v{i}"), json!({"reverse": true}))).collect::<serde_json::Map<_, _>>(),
            "calendar": [1, 2],
            "nowhere": {"day": {"timeScale": 15}}
        }
    });
    let read = SavedViews::read(&saved);
    let mail = read.own_of(ViewModule::Mail);
    assert_eq!(mail.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), ["Mine", "No settings"]);
    // An object, a long text and a list of more than texts aren't a setting's value.
    assert_eq!(mail[0].settings.keys().map(String::as_str).collect::<Vec<_>>(), ["arrange", "reverse"]);
    assert!(read.own_of(ViewModule::Calendar).is_empty());
    assert_eq!(read.own_of(ViewModule::People).len(), VIEWS_MAX);
    assert_eq!(read.current.keys().map(String::as_str).collect::<Vec<_>>(), ["mail", "tasks:todo"]);
    assert_eq!(read.changed.keys().map(String::as_str).collect::<Vec<_>>(), ["mail", "tasks:todo"]);
    assert_eq!(read.changed["mail"].keys().map(String::as_str).collect::<Vec<_>>(), ["oneLine"], "a code, with settings");
    assert_eq!(read.changed["mail"]["oneLine"].keys().map(String::as_str).collect::<Vec<_>>(), ["arrange"]);
    assert_eq!(read.changed["tasks:todo"].len(), CHANGED_MAX);
    // Nothing at all, or the wrong kind: none, without an error.
    for odd in [json!(null), json!(3), json!("views"), json!([1, 2]), json!({"own": [], "current": []})] {
        assert!(SavedViews::read(&odd).is_empty(), "{odd}");
    }
    // Within the preferences: a damaged `views` reads for what it holds, the rest as saved.
    let mut prefs = serde_json::to_value(Prefs { keep_days: 250, ..Default::default() }).unwrap();
    prefs["views"] = saved;
    let (p, unread) = Prefs::from_saved(&prefs).unwrap();
    assert!(unread.is_empty(), "{unread:?}");
    assert_eq!((p.keep_days, p.views.own_of(ViewModule::Mail).len()), (250, 2));
}

/// Saved and read again, the views are as they were; none saved leaves the setting out.
#[test]
fn views_read_back_as_saved() {
    let mut p = Prefs::default();
    assert!(serde_json::to_value(&p).unwrap().get("views").is_none(), "nothing saved without views");
    p.views.own.insert(
        "tasks".into(),
        vec![OwnView { name: "Late first".into(), settings: [("view".to_string(), json!("overdue")), ("reverse".to_string(), json!(true))].into() }],
    );
    p.views.current.insert("tasks:todo".into(), ViewRef::Own("Late first".into()));
    p.views.current.insert("mail".into(), ViewRef::Quatrelle("oneLine".into()));
    p.views.changed.insert("tasks:todo".into(), [("simple".to_string(), [("arrange".to_string(), json!("importance"))].into())].into());
    let saved = serde_json::to_value(&p).unwrap();
    assert_eq!(saved["views"]["current"]["mail"], json!({"quatrelle": "oneLine"}));
    assert_eq!(saved["views"]["changed"], json!({"tasks:todo": {"simple": {"arrange": "importance"}}}));
    let (q, unread) = Prefs::from_saved(&saved).unwrap();
    assert!(unread.is_empty());
    assert_eq!(q.views, p.views);
}

/// Every Quatrelle view's settings are the module's own, each with a value it takes.
#[test]
fn quatrelle_views_set_only_what_their_module_has() {
    for m in ViewModule::ALL {
        let views = quatrelle_views(m);
        assert!(!views.is_empty());
        for q in views {
            let look = looks::quatrelle_look(m, q.code).unwrap();
            for (k, v) in &look {
                assert_eq!(normal(m, k, v).as_ref(), Some(v), "{m:?} {} {k}", q.code);
            }
            if let Some(key) = primary(m) {
                assert_eq!(look.get(key), Some(&json!(q.code)), "{m:?}: its code is its {key}");
            }
        }
        assert!(looks::quatrelle_look(m, "noSuchView").is_none());
    }
}
