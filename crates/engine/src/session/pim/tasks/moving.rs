// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! A task moved to another list, and a category put on or taken off it.
//!
//! Between two lists kept on this computer, a move changes the list it's in, nothing more. Where
//! a server keeps the tasks (Exchange), or to another account, the task is taken out of where it
//! was (deleted there at the next sync, or held while a sync may be making it there) and made
//! in the other list under a uid of its own: a sync under way, sending the task as it was, can
//! never then give the copy moved its old place back.

use super::*;

/// The most categories a task keeps, and the longest one, in characters (as a contact's).
const MAX_TASK_CATEGORIES: usize = 20;
const MAX_CATEGORY_CHARS: usize = 100;

impl Session {
    /// Why task `uid` can't be moved to the My Tasks list `to` (a [`Self::task_lists`] id);
    /// `None`: it can.
    pub fn task_move_refused(&self, uid: &str, to: &str) -> Option<&'static str> {
        let Some(t) = self.find_task(uid) else { return Some("no such task") };
        let Some(list) = self.task_list(to) else { return Some("no such task list") };
        if list.id == "todo" {
            return Some("the To-Do List gathers every list's tasks: pick one of an account's lists");
        }
        if list.read_only {
            return Some(crate::ARCHIVE_READ_ONLY);
        }
        if list.mailbox.is_some() {
            return Some("a shared mailbox's tasks aren't changed from here");
        }
        let account = list.account.as_deref().unwrap_or_default();
        if account == t.account && list.list.as_deref().unwrap_or_default() == t.list {
            return Some("the task is in that list already");
        }
        None
    }

    /// Move task `uid` to the My Tasks list `to`: its uid afterwards, its account and list.
    pub fn move_task(&mut self, uid: &str, to: &str) -> CmdResult {
        if let Some(why) = self.task_move_refused(uid, to) {
            return Err(CmdError::Disabled(why.into()));
        }
        let from = self.find_task(uid).ok_or_else(|| CmdError::Params(format!("no task `{uid}`")))?;
        let target = self.task_list(to).ok_or_else(|| CmdError::Params(format!("no task list `{to}`")))?;
        let account = target.account.clone().unwrap_or_default();
        let list = target.list.clone().unwrap_or_default();
        let same = account == from.account;
        if same && !self.tasks_sync(&account) {
            let p = self.pim_mut(&account);
            for t in p.tasks.iter_mut().filter(|t| t.task.uid == uid) {
                t.list.clone_from(&list);
            }
            self.after_pim_change(&account, false);
            return Ok(serde_json::json!({"uid": uid, "account": account, "list": to}));
        }
        let (src, was, src_remote) = self.take_task(uid)?;
        let new_uid = self.new_uid();
        let remote = self.tasks_sync(&account);
        let mut task = was.task;
        task.uid.clone_from(&new_uid);
        task.modified = self.clock.now;
        let p = self.pim_mut(&account);
        p.tasks.push(StoredTask { task, list, dirty: remote, ..Default::default() });
        if !same {
            self.after_pim_change(&src, src_remote);
        }
        self.after_pim_change(&account, remote || (same && src_remote));
        Ok(serde_json::json!({"uid": new_uid, "account": account, "list": to}))
    }

    /// Put category `name` on task `uid`, or take it off (`on` false; none: the other way from
    /// how it is). At most [`MAX_TASK_CATEGORIES`], each of at most [`MAX_CATEGORY_CHARS`]
    /// characters, without control characters.
    pub fn categorize_task(&mut self, uid: &str, name: &str, on: Option<bool>) -> CmdResult {
        let name: String = name.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_string();
        if name.is_empty() || name.chars().count() > MAX_CATEGORY_CHARS {
            return Err(CmdError::Params(format!("a category is 1 to {MAX_CATEGORY_CHARS} characters")));
        }
        let t = self.find_task(uid).ok_or_else(|| CmdError::Params(format!("no task `{uid}`")))?;
        let has = t.task.categories.iter().any(|c| c.eq_ignore_ascii_case(&name));
        let on = on.unwrap_or(!has);
        let mut list = t.task.categories.clone();
        if on && !has {
            if list.len() >= MAX_TASK_CATEGORIES {
                return Err(CmdError::Params(format!("a task has at most {MAX_TASK_CATEGORIES} categories")));
            }
            list.push(name.clone());
        } else if !on {
            list.retain(|c| !c.eq_ignore_ascii_case(&name));
        }
        self.update_task(uid, TaskChange { categories: Some(list.clone()), ..Default::default() })?;
        Ok(serde_json::json!({"uid": uid, "category": name, "on": on, "categories": list}))
    }
}
