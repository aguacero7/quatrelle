// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Engine tests: the calendar's View tab: seven days from today, the time scale, the working
//! hours, and the tasks due listed under the days.

use quatrelle_model::pim::{Task, TaskStatus};

use super::*;
use crate::{CalMode, Prefs, TIME_SCALES, TaskRef, TodoRef, due_by_day};

fn today(s: &Session) -> i64 {
    quatrelle_model::dates::today(&s.clock)
}

fn ymd(day: i64) -> String {
    let (y, m, d) = quatrelle_model::dates::civil_from_days(day);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Next 7 days: seven days from the one asked for, whatever day of the week; a step moves by
/// seven; a date that isn't one changes nothing.
#[test]
fn seven_days_start_on_the_day_shown() {
    let mut s = sample_session("seven-days");
    let today = today(&s);
    let r = s.run("calendar.view", &json!({"mode": "sevenDays", "date": "today"})).unwrap();
    assert_eq!(r["mode"], "sevenDays");
    assert_eq!(s.cal_days(), (today, today + 7));
    s.run("calendar.goto", &json!({"step": 1})).unwrap();
    assert_eq!(s.cal_days(), (today + 7, today + 14));
    s.run("calendar.view", &json!({"mode": "sevenDays", "date": ymd(today + 2)})).unwrap();
    assert_eq!(s.cal_days(), (today + 2, today + 9), "from the day given, not its Monday");
    for bad in [json!({"mode": "day", "date": "2026-13-40"}), json!({"mode": "sideways"}), json!({"mode": 7}), json!({"mode": "day", "date": "x"})] {
        assert!(s.run("calendar.view", &bad).is_err(), "{bad}");
        assert_eq!((s.cal_mode, s.cal_days()), (CalMode::SevenDays, (today + 2, today + 9)), "{bad} changed nothing");
    }
    // The week, as before.
    s.run("calendar.view", &json!({"mode": "week"})).unwrap();
    assert_eq!(s.cal_days().1 - s.cal_days().0, 7);
    assert_eq!((s.cal_days().0 + 3).rem_euclid(7), 0, "a week starts on Monday");
    done(s);
}

/// The time scale is one of Outlook's, kept with the settings; anything else is refused, and a
/// settings file that says another reads as the half hour.
#[test]
fn the_time_scale_is_one_of_six_and_kept() {
    let mut s = sample_session("time-scale");
    assert_eq!(s.run("calendar.timeScale", &json!({})).unwrap()["minutes"], 30);
    for m in TIME_SCALES {
        assert_eq!(s.run("calendar.timeScale", &json!({"minutes": m})).unwrap()["minutes"], m);
        assert_eq!(s.prefs.calendar_look.scale(), m);
    }
    for bad in [json!({"minutes": 20}), json!({"minutes": -5}), json!({"minutes": "15"}), json!({"minutes": 1e300}), json!({"minutes": 285})] {
        assert!(s.run("calendar.timeScale", &bad).is_err(), "{bad}");
        assert_eq!(s.prefs.calendar_look.scale(), 5, "{bad} changed nothing");
    }
    let (back, unread) = Prefs::from_saved(&s.prefs.to_saved()).unwrap();
    assert!(unread.is_empty());
    assert_eq!(back.calendar_look.scale(), 5, "kept with the settings");
    let mut odd = s.prefs.to_saved();
    odd["calendarLook"]["timeScale"] = json!(7);
    assert_eq!(Prefs::from_saved(&odd).unwrap().0.calendar_look.scale(), 30, "one not offered reads as the half hour");
    odd["calendarLook"] = json!("sideways");
    let (read, unread) = Prefs::from_saved(&odd).unwrap();
    assert_eq!((read.calendar_look.scale(), unread), (30, vec!["calendarLook".to_string()]), "a setting that isn't one starts afresh");
    done(s);
}

/// The working hours: set on the half hour, starting before they end; only them drawn, or the
/// whole day.
#[test]
fn working_hours_are_set_on_the_half_hour() {
    let mut s = sample_session("work-hours");
    let r = s.run("calendar.workHours", &json!({})).unwrap();
    assert_eq!((r["only"].clone(), r["start"].clone(), r["end"].clone()), (json!(false), json!("08:00"), json!("17:00")));
    let r = s.run("calendar.workHours", &json!({"start": "07:30", "end": "16:00", "only": true})).unwrap();
    assert_eq!((r["only"].clone(), r["start"].clone(), r["end"].clone()), (json!(true), json!("07:30"), json!("16:00")));
    assert_eq!(s.prefs.calendar_look.work_hours(), (450, 960));
    s.run("calendar.workHours", &json!({"end": "18:30"})).unwrap();
    assert_eq!(s.prefs.calendar_look.work_hours(), (450, 1110), "the start stays");
    for bad in [
        json!({"start": "19:00"}),
        json!({"start": "08:15"}),
        json!({"end": "25:00"}),
        json!({"start": 8}),
        json!({"start": "09:00", "end": "09:00"}),
        json!({"only": "yes"}),
    ] {
        assert!(s.run("calendar.workHours", &bad).is_err(), "{bad}");
        assert_eq!(s.prefs.calendar_look.work_hours(), (450, 1110), "{bad} changed nothing");
        assert!(s.prefs.calendar_look.working_hours_only, "{bad} changed nothing");
    }
    s.run("calendar.workHours", &json!({"only": false})).unwrap();
    assert!(!s.prefs.calendar_look.working_hours_only);
    let (back, _) = Prefs::from_saved(&s.prefs.to_saved()).unwrap();
    assert_eq!(back.calendar_look.work_hours(), (450, 1110), "kept with the settings");
    done(s);
}

/// The Daily Task List: each task and flagged message not done under the day it's due, what's
/// late under today, nothing for what's done or has no due day.
#[test]
fn the_tasks_due_are_listed_under_their_day() {
    let mut s = sample_session("daily-tasks");
    let today = today(&s);
    assert_eq!(s.run("calendar.dailyTasks", &json!({})).unwrap()["on"], true);
    assert!(s.prefs.calendar_look.daily_tasks);
    assert_eq!(s.run("calendar.dailyTasks", &json!({"on": false})).unwrap()["on"], false);
    s.run("calendar.view", &json!({"mode": "sevenDays", "date": "today"})).unwrap();
    let r = s.run("calendar.tasksDue", &json!({})).unwrap();
    let days = r.as_array().unwrap();
    assert_eq!(days.len(), 7, "the days shown");
    let subjects =
        |i: usize| -> Vec<String> { days[i]["tasks"].as_array().unwrap().iter().map(|t| t["subject"].as_str().unwrap().to_string()).collect() };
    assert_eq!(days[0]["date"], ymd(today));
    let first = subjects(0);
    assert!(first.contains(&"Approve the poster proof".to_string()), "late, under today: {first:?}");
    assert!(first.contains(&"Send the budget to Zoe".to_string()), "{first:?}");
    assert!(subjects(2).contains(&"Listen to sound mix v3".to_string()), "{:?}", subjects(2));
    let all: Vec<String> = (0..7).flat_map(subjects).collect();
    assert!(!all.iter().any(|t| t == "Pay the print shop" || t == "Fox turnarounds: side view"), "done, or no due day: {all:?}");
    // Asked for other days: none late under a day that isn't today.
    let r = s.run("calendar.tasksDue", &json!({"from": ymd(today + 1), "days": 3})).unwrap();
    let later: Vec<&str> =
        r.as_array().unwrap().iter().flat_map(|d| d["tasks"].as_array().unwrap().iter().map(|t| t["subject"].as_str().unwrap())).collect();
    assert_eq!(later, ["Listen to sound mix v3"]);
    for bad in [json!({"from": "tomorrow"}), json!({"from": 5}), json!({"from": "2026-02-30T10:00"})] {
        assert!(s.run("calendar.tasksDue", &bad).is_err(), "{bad}");
    }
    assert!(s.run("calendar.tasksDue", &json!({"days": 1_000_000})).unwrap().as_array().unwrap().len() <= 42);
    done(s);
}

/// A day with more tasks than it lists says how many it leaves out; one done isn't listed.
#[test]
fn a_day_lists_so_many_tasks_and_counts_the_rest() {
    let row = |n: usize, due: i64, done: bool| {
        let mut task = Task { uid: format!("t{n}"), subject: format!("Task {n}"), due: Some(due), ..Default::default() };
        if done {
            task.status = TaskStatus::Completed;
        }
        TodoRef::Task(TaskRef { account: "a".into(), task, list: String::new() })
    };
    let mut list: Vec<TodoRef> = (0..crate::DAILY_TASKS_MAX + 5).map(|n| row(n, 100, false)).collect();
    list.push(row(999, 101, true));
    list.push(row(1000, 90, false));
    let by_day = due_by_day(&list, 99, 3, 99);
    assert_eq!(by_day.len(), 3);
    assert_eq!(by_day[0].0.len(), 1, "the late one under today");
    assert_eq!((by_day[1].0.len(), by_day[1].1), (crate::DAILY_TASKS_MAX, 5));
    assert!(by_day[2].0.is_empty(), "a done one isn't listed");
    assert!(due_by_day(&list, i64::MIN, i64::MAX, i64::MAX).len() <= 42, "bounded, whatever is asked");
    assert!(due_by_day(&list, i64::MAX, 7, 0).iter().all(|(rows, _)| rows.is_empty()));
}
