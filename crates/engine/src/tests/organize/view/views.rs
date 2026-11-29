// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Engine tests: saved views (View › Current view): Quatrelle's and the person's own, by module,
//! listed, applied, saved, renamed, deleted and reset; the view shown in the Calendar, People and
//! Tasks following what the ribbon picks; People's look (`contacts.view`); junk refused.

use super::*;

fn views(s: &mut Session, p: Value) -> Value {
    s.run("view.views", &p).unwrap()
}

/// The names of the views listed, Quatrelle's by code and the person's by name.
fn listed(v: &Value) -> Vec<String> {
    v["views"].as_array().unwrap().iter().map(|x| x.get("view").or(x.get("name")).and_then(Value::as_str).unwrap_or_default().to_string()).collect()
}

/// Mail: Quatrelle's three views, Standard shown at first; one applied sets what it says; a
/// change makes it changed; Reset view puts it back; the filter is a view's too.
#[test]
fn mail_views_are_applied_changed_and_reset() {
    let mut s = sample_session("views-mail");
    let v = views(&mut s, json!({"module": "mail"}));
    assert_eq!(listed(&v), ["standard", "oneLine", "preview"]);
    assert_eq!((v["current"].clone(), v["changed"].clone()), (json!({"view": "standard"}), json!(false)));
    // The module shown is the default.
    assert_eq!(views(&mut s, json!({}))["module"], "mail");

    s.run("view.apply", &json!({"view": "oneLine"})).unwrap();
    assert_eq!((s.prefs.list_layout, s.prefs.show_preview), (crate::ListLayout::Table, false));
    assert_eq!(views(&mut s, json!({}))["current"], json!({"view": "oneLine"}));
    assert!(!s.view_changed(crate::ViewModule::Mail, ""));
    // Changed by the ribbon: the view shown stays, changed.
    s.run("view.arrange", &json!({"by": "from"})).unwrap();
    s.run("list.filter", &json!({"value": "unread"})).unwrap();
    s.run("view.column", &json!({"name": "size", "on": false})).unwrap();
    let v = views(&mut s, json!({}));
    assert_eq!((v["current"].clone(), v["changed"].clone()), (json!({"view": "oneLine"}), json!(true)));
    assert_eq!(v["settings"]["hiddenColumns"], json!(["size"]));
    let r = s.run("view.reset", &json!({})).unwrap();
    assert_eq!(r["reset"], true);
    assert_eq!((s.prefs.arrange, s.filter, s.prefs.hidden_columns.len()), (crate::Arrange::Date, ListFilter::All, 0));
    assert_eq!(s.prefs.list_layout, crate::ListLayout::Table, "still the view's");
    assert_eq!(s.run("view.reset", &json!({})).unwrap()["reset"], false, "nothing to reset");
    // Unknown views, or both or neither named: refused, nothing changed.
    for bad in [json!({"view": "huge"}), json!({"name": "Nobody's"}), json!({"view": "standard", "name": "x"}), json!({}), json!({"view": 3})] {
        assert!(s.run("view.apply", &bad).is_err(), "{bad}");
    }
    assert_eq!(views(&mut s, json!({}))["current"], json!({"view": "oneLine"}));
    done(s);
}

/// The person's own: saved from what's shown (then shown), refused twice under a name unless
/// replaced, renamed (wherever shown), deleted (what's set stays, Quatrelle's shown); 64
/// characters and 30 views at most.
#[test]
fn own_views_are_saved_renamed_and_deleted() {
    let mut s = sample_session("views-own");
    s.run("view.arrange", &json!({"by": "subject"})).unwrap();
    s.run("view.conversations", &json!({"on": true})).unwrap();
    let v = s.run("view.saveAs", &json!({"module": "mail", "name": "  By subject "})).unwrap();
    assert_eq!((v["current"].clone(), v["changed"].clone()), (json!({"name": "By subject"}), json!(false)));
    assert_eq!(listed(&v), ["standard", "oneLine", "preview", "By subject"]);
    // Another view, then back: what it was saved with.
    s.run("view.apply", &json!({"view": "standard"})).unwrap();
    assert!(!s.prefs.conversations && s.prefs.arrange == crate::Arrange::Date);
    s.run("view.apply", &json!({"name": "by SUBJECT"})).unwrap();
    assert!(s.prefs.conversations && s.prefs.arrange == crate::Arrange::Subject);
    assert_eq!(views(&mut s, json!({}))["current"], json!({"name": "By subject"}), "named as kept");
    // The same name again: refused, unless replaced (which keeps its name as it was).
    s.run("view.reverseSort", &json!({"on": true})).unwrap();
    assert!(s.run("view.saveAs", &json!({"name": "by subject"})).is_err());
    assert!(s.run("view.saveAs", &json!({"name": "by subject", "replace": "yes"})).is_err());
    s.run("view.saveAs", &json!({"name": "by subject", "replace": true})).unwrap();
    assert_eq!(s.prefs.views.own_of(crate::ViewModule::Mail)[0].name, "By subject");
    assert_eq!(s.prefs.views.own_of(crate::ViewModule::Mail)[0].settings["reverse"], json!(true));
    // Renamed, still shown; not onto another of theirs; Quatrelle's keep their names.
    s.run("view.saveAs", &json!({"name": "Other"})).unwrap();
    s.run("view.apply", &json!({"name": "By subject"})).unwrap();
    assert!(s.run("view.renameView", &json!({"name": "By subject", "to": "other"})).is_err());
    assert!(s.run("view.renameView", &json!({"name": "standard", "to": "Mine"})).is_err());
    s.run("view.renameView", &json!({"name": "By subject", "to": "Subjects"})).unwrap();
    assert_eq!(views(&mut s, json!({}))["current"], json!({"name": "Subjects"}));
    s.run("view.renameView", &json!({"name": "subjects", "to": "SUBJECTS"})).unwrap();
    assert_eq!(views(&mut s, json!({}))["current"], json!({"name": "SUBJECTS"}), "a new case of its own name");
    // Deleted: what's set stays, Quatrelle's first view is shown (changed).
    s.run("view.deleteView", &json!({"name": "subjects"})).unwrap();
    let v = views(&mut s, json!({}));
    assert_eq!((v["current"].clone(), v["changed"].clone()), (json!({"view": "standard"}), json!(true)));
    assert!(s.prefs.conversations, "what's set stays");
    assert!(s.run("view.deleteView", &json!({"name": "subjects"})).is_err(), "gone");
    assert!(s.run("view.deleteView", &json!({"name": "standard"})).is_err(), "Quatrelle's can't be deleted");
    // Names: 1 to 64 characters, no control character.
    for bad in [json!(""), json!("  "), json!("a\nb"), json!("x".repeat(65)), json!(5)] {
        assert!(s.run("view.saveAs", &json!({"name": bad})).is_err(), "{bad}");
    }
    s.run("view.saveAs", &json!({"name": "é".repeat(64)})).unwrap();
    // 30 at most.
    let have = s.prefs.views.own_of(crate::ViewModule::Mail).len();
    for i in have..crate::VIEWS_MAX {
        s.run("view.saveAs", &json!({"name": format!("View {i}")})).unwrap();
    }
    assert!(s.run("view.saveAs", &json!({"name": "One too many"})).is_err());
    assert_eq!(s.prefs.views.own_of(crate::ViewModule::Mail).len(), crate::VIEWS_MAX);
    s.run("view.saveAs", &json!({"name": "View 3", "replace": true})).unwrap();
    done(s);
}

/// The Calendar: a view by arrangement; picking an arrangement on the ribbon shows its view; the
/// person's is shown while its arrangement is in place; the time scale is a view's but in Month.
#[test]
fn calendar_views_follow_the_arrangement() {
    let mut s = sample_session("views-calendar");
    let cal = json!({"module": "calendar"});
    let v = views(&mut s, cal.clone());
    assert_eq!(listed(&v), ["day", "workWeek", "week", "month", "sevenDays", "schedule"]);
    assert_eq!(v["current"], json!({"view": "week"}));
    s.run("view.apply", &json!({"module": "calendar", "view": "month"})).unwrap();
    assert_eq!(s.cal_mode, crate::CalMode::Month);
    s.run("calendar.view", &json!({"mode": "day"})).unwrap();
    assert_eq!(views(&mut s, cal.clone())["current"], json!({"view": "day"}), "as the ribbon picked it");
    s.run("calendar.timeScale", &json!({"minutes": 15})).unwrap();
    assert!(s.view_changed(crate::ViewModule::Calendar, ""));
    s.run("view.saveAs", &json!({"module": "calendar", "name": "Fine day"})).unwrap();
    s.run("calendar.view", &json!({"mode": "month"})).unwrap();
    let v = views(&mut s, cal.clone());
    assert_eq!((v["current"].clone(), v["changed"].clone()), (json!({"view": "month"}), json!(false)), "no time scale in Month");
    s.run("calendar.view", &json!({"mode": "day"})).unwrap();
    assert_eq!(views(&mut s, cal.clone())["current"], json!({"name": "Fine day"}), "theirs again with its arrangement");
    s.run("view.apply", &json!({"module": "calendar", "view": "day"})).unwrap();
    assert_eq!(s.prefs.calendar_look.scale(), 30);
    assert_eq!(views(&mut s, cal.clone())["current"], json!({"view": "day"}));
    done(s);
}

/// People: its look set by `contacts.view` (checked whole first), its views by look, the List
/// view's columns and sort a view's only in the List view.
#[test]
fn people_views_and_their_look() {
    let mut s = sample_session("views-people");
    let r = s.run("contacts.view", &json!({"view": "phone", "column": "birthday", "sort": "company", "descending": true})).unwrap();
    assert_eq!(r["columns"], json!(["company", "title", "email", "business", "mobile", "birthday"]));
    assert_eq!((r["sort"].clone(), r["descending"].clone()), (json!("company"), json!(true)));
    // Hiding the column sorted by sorts by name; one wrong value changes nothing.
    let r = s.run("contacts.view", &json!({"column": "company", "on": false})).unwrap();
    assert_eq!(r["sort"], Value::Null);
    for bad in [
        json!({"view": "wall"}),
        json!({"columns": ["shoeSize"]}),
        json!({"sort": 4}),
        json!({"descending": "no"}),
        json!({"view": "cards", "on": 1}),
    ] {
        assert!(s.run("contacts.view", &bad).is_err(), "{bad}");
    }
    assert_eq!(s.prefs.people_view, crate::PeopleView::Phone);
    let people = json!({"module": "people"});
    let v = views(&mut s, people.clone());
    assert_eq!(listed(&v), ["people", "cards", "phone"]);
    assert_eq!((v["current"].clone(), v["changed"].clone()), (json!({"view": "phone"}), json!(true)));
    s.run("view.reset", &people).unwrap();
    assert_eq!(s.prefs.people_list, crate::PeopleList::default());
    s.run("contacts.view", &json!({"columns": ["email"], "sort": "email"})).unwrap();
    s.run("view.saveAs", &json!({"module": "people", "name": "Emails"})).unwrap();
    s.run("contacts.view", &json!({"view": "cards"})).unwrap();
    let v = views(&mut s, people.clone());
    assert_eq!((v["current"].clone(), v["changed"].clone()), (json!({"view": "cards"}), json!(false)), "the List view's columns aren't the cards'");
    s.run("view.apply", &json!({"module": "people", "view": "phone"})).unwrap();
    s.run("view.apply", &json!({"module": "people", "name": "Emails"})).unwrap();
    assert_eq!((s.prefs.people_list.columns.clone(), s.prefs.people_list.sort), (vec![crate::PeopleColumn::Email], Some(crate::PeopleColumn::Email)));
    done(s);
}

/// Tasks: views by the list's view, each list its own view shown; a list that isn't, refused.
#[test]
fn task_views_are_each_lists() {
    let mut s = sample_session("views-tasks");
    let todo = json!({"module": "tasks"});
    let own = json!({"module": "tasks", "list": "sample"});
    assert_eq!(views(&mut s, todo.clone())["list"], "todo");
    assert_eq!(listed(&views(&mut s, todo.clone())).len(), 7);
    s.run("task.view", &json!({"list": "sample", "view": "detailed", "arrange": "importance", "reverse": true})).unwrap();
    s.run("view.saveAs", &json!({"module": "tasks", "list": "sample", "name": "Important first"})).unwrap();
    assert_eq!(views(&mut s, own.clone())["current"], json!({"name": "Important first"}));
    assert_eq!(views(&mut s, todo.clone())["current"], json!({"view": "simple"}), "the To-Do List shows its own");
    s.run("view.apply", &json!({"module": "tasks", "name": "Important first"})).unwrap();
    assert_eq!(s.task_view("todo").1, quatrelle_model::pim::tasks::TaskArrange::Importance);
    assert!(s.task_reversed("todo"));
    // Prioritized orders by importance whatever the arrangement: it isn't the view's.
    s.run("view.apply", &json!({"module": "tasks", "view": "prioritized"})).unwrap();
    assert!(!s.view_changed(crate::ViewModule::Tasks, "todo"));
    assert!(views(&mut s, todo.clone())["settings"].get("arrange").is_none());
    for bad in [
        json!({"module": "tasks", "list": "nowhere"}),
        json!({"module": "tasks", "list": 3}),
        json!({"module": "notes"}),
        json!({"module": ["mail"]}),
    ] {
        assert!(s.run("view.views", &bad).is_err(), "{bad}");
    }
    s.run("view.module", &json!({"name": "notes"})).unwrap();
    assert!(s.run("view.views", &json!({})).is_err(), "Notes have no views");
    done(s);
}

/// A saved view that names a setting this version doesn't know, or a value one doesn't take,
/// is applied without it, and says so; a module's other settings are left as they are.
#[test]
fn unknown_settings_are_skipped() {
    let mut s = sample_session("views-unknown");
    s.prefs.views = crate::SavedViews::read(
        &json!({"own": {"mail": [{"name": "From later", "settings": {"arrange": "from", "layout": "hologram", "glow": true, "filter": "unread"}}]}}),
    );
    let r = s.run("view.apply", &json!({"name": "From later"})).unwrap();
    let mut skipped: Vec<&str> = r["skipped"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    skipped.sort();
    assert_eq!(skipped, ["glow", "layout"]);
    assert_eq!((s.prefs.arrange, s.filter, s.prefs.list_layout), (crate::Arrange::From, ListFilter::Unread, crate::ListLayout::Auto));
    assert!(!s.view_changed(crate::ViewModule::Mail, ""), "what it can't set isn't a change");
    done(s);
}

/// Junk for the views' commands: never a panic, never a view saved from it.
#[test]
fn views_commands_survive_junk() {
    let mut s = sample_session("views-junk");
    let ids = ["view.views", "view.apply", "view.saveAs", "view.renameView", "view.deleteView", "view.reset", "contacts.view"];
    let long = "x".repeat(100_000);
    let junk = [
        json!({"module": "MAIL"}),
        json!({"module": "tasks", "list": long}),
        json!({"module": "calendar", "view": long, "name": long}),
        json!({"name": {"a": 1}, "to": [1], "replace": null}),
        json!({"name": "\u{0}", "to": "\u{202e}"}),
        json!({"columns": vec!["company"; 10_000], "column": "", "sort": {"x": 1}}),
        json!({"module": "people", "name": "ok", "to": long}),
    ];
    for id in ids {
        for p in &junk {
            let _ = s.run(id, p);
        }
    }
    assert!(
        crate::ViewModule::ALL.iter().all(|m| s.prefs.views.own_of(*m).iter().all(|v| crate::view_name(&v.name).as_deref() == Some(v.name.as_str())))
    );
    done(s);
}
