// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Engine tests: saved views (View › Current view): Quatrelle's and the person's own, by module,
//! listed, applied, saved, renamed, deleted and reset; each change made while a view is shown
//! kept in it, for next time too; the view shown in the Calendar, People and Tasks following
//! what the ribbon picks; People's look (`contacts.view`); junk refused.

use super::*;

fn views(s: &mut Session, p: Value) -> Value {
    s.run("view.views", &p).unwrap()
}

/// The names of the views listed, Quatrelle's by code and the person's by name.
fn listed(v: &Value) -> Vec<String> {
    v["views"].as_array().unwrap().iter().map(|x| x.get("view").or(x.get("name")).and_then(Value::as_str).unwrap_or_default().to_string()).collect()
}

/// Mail: Quatrelle's three views, Standard shown at first; one applied sets what it says; a
/// change is kept in it (another view, then back: there again; read back for next time, the
/// filter with it) and makes it changed; Reset view puts it back as made.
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
    // Changed by the ribbon: the view shown stays, changed, and keeps what's changed.
    s.run("view.arrange", &json!({"by": "from"})).unwrap();
    s.run("list.filter", &json!({"value": "unread"})).unwrap();
    s.run("view.column", &json!({"name": "size", "on": false})).unwrap();
    let v = views(&mut s, json!({}));
    assert_eq!((v["current"].clone(), v["changed"].clone()), (json!({"view": "oneLine"}), json!(true)));
    assert_eq!(v["settings"]["hiddenColumns"], json!(["size"]));
    assert_eq!(
        s.prefs.views.changed["mail"]["oneLine"],
        [("arrange", json!("from")), ("filter", json!("unread")), ("hiddenColumns", json!(["size"]))]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
        "only what differs from how it was made"
    );
    let listed_one = |v: &Value| v["views"].as_array().unwrap().iter().find(|x| x["view"] == "oneLine").map(|x| x["settings"]["arrange"].clone());
    assert_eq!(listed_one(&v), Some(json!("from")), "listed as it's kept");
    // Another view: as it was made; then back: what was changed comes back.
    s.run("view.apply", &json!({"view": "standard"})).unwrap();
    assert_eq!((s.prefs.arrange, s.filter, s.prefs.hidden_columns.len()), (crate::Arrange::Date, ListFilter::All, 0));
    assert_eq!(s.prefs.list_layout, crate::ListLayout::Auto);
    assert!(!s.view_changed(crate::ViewModule::Mail, ""));
    s.run("view.apply", &json!({"view": "oneLine"})).unwrap();
    assert_eq!((s.prefs.arrange, s.filter, s.prefs.list_layout), (crate::Arrange::From, ListFilter::Unread, crate::ListLayout::Table));
    assert!(s.prefs.hidden_columns.contains("size") && s.view_changed(crate::ViewModule::Mail, ""));
    // Kept for next time: read back as it was, and the filter (the preferences don't keep it)
    // taken from the view shown as the app starts.
    let (back, unread) = crate::Prefs::from_saved(&s.prefs.to_saved()).unwrap();
    assert!(unread.is_empty(), "{unread:?}");
    assert_eq!(back.views, s.prefs.views);
    let mut next = sample_session("views-mail-next");
    next.prefs = back;
    next.restore_views();
    assert_eq!((next.filter, next.current_view(crate::ViewModule::Mail, "")), (ListFilter::Unread, crate::ViewRef::Quatrelle("oneLine".into())));
    assert!(next.view_changed(crate::ViewModule::Mail, ""));
    done(next);
    let r = s.run("view.reset", &json!({})).unwrap();
    assert_eq!(r["reset"], true);
    assert_eq!((s.prefs.arrange, s.filter, s.prefs.hidden_columns.len()), (crate::Arrange::Date, ListFilter::All, 0));
    assert_eq!(s.prefs.list_layout, crate::ListLayout::Table, "still the view's");
    assert!(s.prefs.views.changed.is_empty(), "as it was made: nothing kept");
    assert_eq!(s.run("view.reset", &json!({})).unwrap()["reset"], false, "nothing to reset");
    // Unknown views, or both or neither named: refused, nothing changed.
    for bad in [json!({"view": "huge"}), json!({"name": "Nobody's"}), json!({"view": "standard", "name": "x"}), json!({}), json!({"view": 3})] {
        assert!(s.run("view.apply", &bad).is_err(), "{bad}");
    }
    assert_eq!(views(&mut s, json!({}))["current"], json!({"view": "oneLine"}));
    done(s);
}

/// The person's own: saved from what's shown (then shown), keeping each change made while
/// shown (nothing to reset), refused twice under a name unless replaced, renamed (wherever
/// shown), deleted (Quatrelle's shown, as it's kept); 64 characters and 30 views at most.
#[test]
fn own_views_are_saved_renamed_and_deleted() {
    let mut s = sample_session("views-own");
    s.run("view.arrange", &json!({"by": "subject"})).unwrap();
    s.run("view.conversations", &json!({"on": true})).unwrap();
    assert!(s.view_changed(crate::ViewModule::Mail, ""), "Standard, changed");
    let v = s.run("view.saveAs", &json!({"module": "mail", "name": "  By subject "})).unwrap();
    assert_eq!((v["current"].clone(), v["changed"].clone()), (json!({"name": "By subject"}), json!(false)));
    assert_eq!(listed(&v), ["standard", "oneLine", "preview", "By subject"]);
    // A change while it's shown is the view's at once: nothing to save, nothing to reset.
    s.run("view.reverseSort", &json!({"on": true})).unwrap();
    assert_eq!(s.prefs.views.own_of(crate::ViewModule::Mail)[0].settings["reverse"], json!(true));
    assert!(!s.view_changed(crate::ViewModule::Mail, ""));
    assert_eq!(s.run("view.reset", &json!({})).unwrap()["reset"], false);
    assert!(s.prefs.reverse_sort, "Reset view leaves the person's as they are");
    // Standard stays as it was changed before the save; Reset view takes it back as made.
    s.run("view.apply", &json!({"view": "standard"})).unwrap();
    assert!(s.prefs.conversations && s.prefs.arrange == crate::Arrange::Subject && !s.prefs.reverse_sort);
    assert_eq!(s.run("view.reset", &json!({})).unwrap()["reset"], true);
    assert!(!s.prefs.conversations && s.prefs.arrange == crate::Arrange::Date);
    // Back to theirs: what it keeps.
    s.run("view.apply", &json!({"name": "by SUBJECT"})).unwrap();
    assert!(s.prefs.conversations && s.prefs.arrange == crate::Arrange::Subject && s.prefs.reverse_sort);
    assert_eq!(views(&mut s, json!({}))["current"], json!({"name": "By subject"}), "named as kept");
    // The same name again: refused, unless replaced (which keeps its name as it was), with
    // what's shown then: Standard as made.
    s.run("view.apply", &json!({"view": "standard"})).unwrap();
    assert!(s.run("view.saveAs", &json!({"name": "by subject"})).is_err());
    assert!(s.run("view.saveAs", &json!({"name": "by subject", "replace": "yes"})).is_err());
    s.run("view.saveAs", &json!({"name": "by subject", "replace": true})).unwrap();
    assert_eq!(s.prefs.views.own_of(crate::ViewModule::Mail)[0].name, "By subject");
    assert_eq!(s.prefs.views.own_of(crate::ViewModule::Mail)[0].settings["reverse"], json!(false));
    assert_eq!(s.prefs.views.own_of(crate::ViewModule::Mail)[0].settings["arrange"], json!("date"));
    // Renamed, still shown; not onto another of theirs; Quatrelle's keep their names.
    s.run("view.saveAs", &json!({"name": "Other"})).unwrap();
    s.run("view.apply", &json!({"name": "By subject"})).unwrap();
    assert!(s.run("view.renameView", &json!({"name": "By subject", "to": "other"})).is_err());
    assert!(s.run("view.renameView", &json!({"name": "standard", "to": "Mine"})).is_err());
    s.run("view.renameView", &json!({"name": "By subject", "to": "Subjects"})).unwrap();
    assert_eq!(views(&mut s, json!({}))["current"], json!({"name": "Subjects"}));
    s.run("view.renameView", &json!({"name": "subjects", "to": "SUBJECTS"})).unwrap();
    assert_eq!(views(&mut s, json!({}))["current"], json!({"name": "SUBJECTS"}), "a new case of its own name");
    // Deleted while shown: Quatrelle's first view is shown, as it's kept.
    s.run("view.conversations", &json!({"on": true})).unwrap();
    assert_eq!(s.prefs.views.own_of(crate::ViewModule::Mail)[0].settings["conversations"], json!(true));
    s.run("view.deleteView", &json!({"name": "subjects"})).unwrap();
    let v = views(&mut s, json!({}));
    assert_eq!((v["current"].clone(), v["changed"].clone()), (json!({"view": "standard"}), json!(false)));
    assert!(!s.prefs.conversations, "Standard's, as it's kept");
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

/// The Calendar: a view by arrangement; picking an arrangement on the ribbon shows Quatrelle's
/// view of it with what's set (the time scale stays, as between the arrangements of Outlook's
/// calendar view), kept in it; the person's takes the arrangement picked, as any change; the
/// time scale is a view's but in Month; Change view shows Quatrelle's as it's kept.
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
    // Another arrangement: the time scale stays, now Week's too.
    s.run("calendar.view", &json!({"mode": "week"})).unwrap();
    assert_eq!(views(&mut s, cal.clone())["current"], json!({"view": "week"}));
    assert_eq!((s.prefs.calendar_look.scale(), s.view_changed(crate::ViewModule::Calendar, "")), (15, true));
    assert_eq!(s.prefs.views.changed["calendar"]["week"]["timeScale"], json!(15));
    s.run("calendar.view", &json!({"mode": "month"})).unwrap();
    let v = views(&mut s, cal.clone());
    assert_eq!((v["current"].clone(), v["changed"].clone()), (json!({"view": "month"}), json!(false)), "no time scale in Month");
    s.run("calendar.view", &json!({"mode": "day"})).unwrap();
    assert_eq!((s.prefs.calendar_look.scale(), s.view_changed(crate::ViewModule::Calendar, "")), (15, true), "Day's, as changed");
    // Change view: Week as it's kept, reset; then Day, still as it's kept.
    s.run("view.apply", &json!({"module": "calendar", "view": "week"})).unwrap();
    s.run("view.reset", &cal).unwrap();
    assert_eq!((s.cal_mode, s.prefs.calendar_look.scale()), (crate::CalMode::Week, 30));
    s.run("view.apply", &json!({"module": "calendar", "view": "day"})).unwrap();
    assert_eq!((s.cal_mode, s.prefs.calendar_look.scale()), (crate::CalMode::Day, 15));
    // The person's: it takes the arrangement picked, and keeps it.
    s.run("view.saveAs", &json!({"module": "calendar", "name": "Fine day"})).unwrap();
    s.run("calendar.view", &json!({"mode": "month"})).unwrap();
    let v = views(&mut s, cal.clone());
    assert_eq!((v["current"].clone(), v["changed"].clone()), (json!({"name": "Fine day"}), json!(false)), "theirs, in Month");
    assert_eq!(s.prefs.views.own_of(crate::ViewModule::Calendar)[0].settings["mode"], json!("month"));
    s.run("calendar.view", &json!({"mode": "day"})).unwrap();
    s.run("calendar.timeScale", &json!({"minutes": 10})).unwrap();
    assert_eq!(views(&mut s, cal.clone())["current"], json!({"name": "Fine day"}));
    assert_eq!(s.prefs.views.own_of(crate::ViewModule::Calendar)[0].settings["timeScale"], json!(10));
    // Quatrelle's Day, as it's kept; Reset view takes it back as made.
    s.run("view.apply", &json!({"module": "calendar", "view": "day"})).unwrap();
    assert_eq!(views(&mut s, cal.clone())["current"], json!({"view": "day"}));
    assert_eq!((s.prefs.calendar_look.scale(), s.view_changed(crate::ViewModule::Calendar, "")), (15, true));
    s.run("view.reset", &cal).unwrap();
    assert_eq!((s.prefs.calendar_look.scale(), s.view_changed(crate::ViewModule::Calendar, "")), (30, false));
    s.run("view.apply", &json!({"module": "calendar", "name": "Fine day"})).unwrap();
    assert_eq!((s.cal_mode, s.prefs.calendar_look.scale()), (crate::CalMode::Day, 10));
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
    // Quatrelle's List view stays as changed before the save; reset, it's as made.
    s.run("view.apply", &json!({"module": "people", "view": "phone"})).unwrap();
    assert_eq!(s.prefs.people_list.columns, vec![crate::PeopleColumn::Email]);
    s.run("view.reset", &people).unwrap();
    assert_eq!(s.prefs.people_list, crate::PeopleList::default());
    // Theirs takes the view picked on the ribbon, and keeps it.
    s.run("view.apply", &json!({"module": "people", "name": "Emails"})).unwrap();
    assert_eq!((s.prefs.people_list.columns.clone(), s.prefs.people_list.sort), (vec![crate::PeopleColumn::Email], Some(crate::PeopleColumn::Email)));
    s.run("contacts.view", &json!({"view": "cards"})).unwrap();
    let v = views(&mut s, people.clone());
    assert_eq!((v["current"].clone(), v["changed"].clone()), (json!({"name": "Emails"}), json!(false)));
    assert_eq!(s.prefs.views.own_of(crate::ViewModule::People)[0].settings["view"], json!("cards"));
    // Without theirs, the List view picked on the ribbon is Quatrelle's, as it's kept: not the
    // columns left from theirs.
    s.run("view.apply", &json!({"module": "people", "view": "cards"})).unwrap();
    s.run("contacts.view", &json!({"view": "phone"})).unwrap();
    let v = views(&mut s, people.clone());
    assert_eq!((v["current"].clone(), v["changed"].clone()), (json!({"view": "phone"}), json!(false)));
    assert_eq!(s.prefs.people_list, crate::PeopleList::default());
    s.run("view.apply", &json!({"module": "people", "name": "Emails"})).unwrap();
    assert_eq!((s.prefs.people_view, s.prefs.people_list.columns.clone()), (crate::PeopleView::Cards, vec![crate::PeopleColumn::Email]));
    done(s);
}

/// Tasks: views by the list's view, each list its own view shown, and Quatrelle's changed in a
/// list only; one of the person's is one view, changed in a list for all those that show it; a
/// list that isn't, refused.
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
    // Theirs changed in one list: the other that shows it shows it so too.
    s.run("task.view", &json!({"list": "sample", "arrange": "start"})).unwrap();
    assert_eq!(s.task_view("todo").1, quatrelle_model::pim::tasks::TaskArrange::StartDate);
    assert_eq!(s.prefs.views.own_of(crate::ViewModule::Tasks)[0].settings["arrange"], json!("start"));
    // Quatrelle's changed in a list: not in another.
    s.run("view.apply", &json!({"module": "tasks", "view": "simple"})).unwrap();
    s.run("task.view", &json!({"arrange": "importance"})).unwrap();
    assert!(s.view_changed(crate::ViewModule::Tasks, "todo"));
    s.run("view.apply", &json!({"module": "tasks", "list": "sample", "view": "simple"})).unwrap();
    assert_eq!(s.task_view("sample").1, quatrelle_model::pim::tasks::TaskArrange::DueDate);
    assert!(!s.view_changed(crate::ViewModule::Tasks, "sample"));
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
    // A change kept in it leaves what it doesn't know as it was, for the version that does.
    s.run("view.arrange", &json!({"by": "subject"})).unwrap();
    let kept = &s.prefs.views.own_of(crate::ViewModule::Mail)[0].settings;
    assert_eq!((kept["arrange"].clone(), kept["glow"].clone(), kept["layout"].clone()), (json!("subject"), json!(true), json!("auto")));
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
