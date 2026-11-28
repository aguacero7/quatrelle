// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! The tasks due on the days the calendar shows (Outlook's Daily Task List): each task and
//! flagged message not done, under the day it's due; what's late, under today.

use super::*;

/// The most rows listed under one day: a day with more says how many are left out.
pub const DAILY_TASKS_MAX: usize = 50;
/// The most days listed at once (the Month view's six weeks).
const DAYS_MAX: i64 = 42;

/// The rows of `list` due on each of the `days` local days from `first`, in the list's order,
/// at most [`DAILY_TASKS_MAX`] a day: a row under the day it's due, one late (due before
/// `today`) under today when today is among them. Done ones and those with no due day aren't
/// listed. Also how many each day leaves out.
pub fn due_by_day(list: &[TodoRef], first: i64, days: i64, today: i64) -> Vec<(Vec<&TodoRef>, usize)> {
    let days = days.clamp(0, DAYS_MAX);
    let mut out: Vec<(Vec<&TodoRef>, usize)> = (0..days).map(|_| (Vec::new(), 0)).collect();
    for row in list.iter().filter(|r| !r.is_complete()) {
        let Some(due) = row.due() else { continue };
        let day = due.max(today);
        let Some(at) = day.checked_sub(first).filter(|d| (0..days).contains(d)).and_then(|d| usize::try_from(d).ok()) else { continue };
        if let Some((rows, left)) = out.get_mut(at) {
            if rows.len() < DAILY_TASKS_MAX {
                rows.push(row);
            } else {
                *left = left.saturating_add(1);
            }
        }
    }
    out
}

impl Session {
    /// The To-Do List's rows due on each of `days` days from `first` ([`due_by_day`]), each day
    /// with how many it leaves out.
    pub fn daily_tasks(&self, first: i64, days: i64) -> Vec<(i64, Vec<TodoRef>, usize)> {
        let today = quatrelle_model::dates::today(&self.clock);
        let list = self.todo("", false);
        due_by_day(&list, first, days, today)
            .into_iter()
            .enumerate()
            .map(|(i, (rows, left))| (first.saturating_add(i64::try_from(i).unwrap_or(0)), rows.into_iter().cloned().collect(), left))
            .collect()
    }
}
