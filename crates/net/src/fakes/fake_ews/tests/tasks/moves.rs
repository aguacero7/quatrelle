// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! A task Outlook made, with more than Quatrelle reads of it (how it repeats, a file, the day it
//! was done), moved here to another list: the item itself goes to that list's folder, with all
//! of that; nothing is deleted or made again, and a change made with the move is written first.

use quatrelle_model::pim::{Pim, TaskStatus};

use super::*;

const WEEKLY: &str = "<t:Task><t:ItemClass>IPM.Task</t:ItemClass><t:Subject>Weekly report</t:Subject>\
     <t:Attachments><t:FileAttachment><t:AttachmentId Id=\"A1\"/><t:Name>model.xlsx</t:Name><t:Content>UEs=</t:Content></t:FileAttachment></t:Attachments>\
     <t:Body BodyType=\"HTML\">&lt;b&gt;Due&lt;/b&gt; on Mondays</t:Body>\
     <t:CompleteDate>2026-11-02T09:30:00Z</t:CompleteDate><t:IsComplete>true</t:IsComplete><t:PercentComplete>100</t:PercentComplete>\
     <t:Recurrence><t:WeeklyRegeneration><t:Interval>1</t:Interval></t:WeeklyRegeneration><t:NoEndRecurrence><t:StartDate>2026-10-05</t:StartDate></t:NoEndRecurrence></t:Recurrence>\
     <t:Status>Completed</t:Status></t:Task>";

/// What the item keeps that Quatrelle doesn't read or write, as it should still be.
fn kept(el: &El) {
    assert!(el.child("Recurrence").is_some_and(|r| r.child("WeeklyRegeneration").is_some()), "how it repeats stays");
    assert_eq!(el.child("Attachments").and_then(|a| a.find("Name")).map(|n| n.text.as_str()), Some("model.xlsx"), "its file stays");
    assert_eq!(el.text_of("CompleteDate"), Some("2026-11-02T09:30:00Z"), "the day it was done stays");
}

#[test]
fn a_task_moved_to_another_list_keeps_what_quatrelle_doesnt_read() {
    let mut d = Data::default();
    d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    d.folder("Deleted Items", None, Some("deleteditems"), "IPF.Note");
    d.folder("Calendar", None, Some("calendar"), "IPF.Appointment");
    d.folder("Contacts", None, Some("contacts"), "IPF.Contact");
    let tasks = d.folder("Tasks", None, Some("tasks"), "IPF.Task");
    let errands = d.folder("Errands", Some(&tasks), None, "IPF.Task");
    d.pim.push(("T1".into(), tasks.clone(), parse(WEEKLY).kids[0].clone()));
    let server = serve(d);
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "zoe@contoso.example").unwrap();
    let errands_list = format!("{}{errands}", crate::ews_pim::TASK_LIST);
    let first = crate::ews_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap();
    assert!(first.errors.is_empty(), "{:?}", first.errors);
    let read = first.tasks.clone().unwrap();
    let weekly = read.iter().find(|t| t.href == "task:T1").expect("read").clone();
    assert_eq!(weekly.task.status, TaskStatus::Completed);

    // Moved to Errands, as the engine records it: the task in its new list, and where the server
    // has it.
    let mut moved = weekly.clone();
    moved.list.clone_from(&errands_list);
    let mut pim = Pim { tasks: vec![moved], task_lists: first.task_lists.clone().unwrap(), ..Default::default() };
    pim.task_moves.insert("task:T1".into(), String::new());
    let second = crate::ews_pim::sync(&c, &pim, 1_792_000_100).unwrap();
    assert!(second.errors.is_empty(), "{:?}", second.errors);
    {
        let data = server.data.lock().unwrap();
        let found: Vec<_> = data.pim.iter().filter(|(_, _, el)| el.text_of("Subject") == Some("Weekly report")).collect();
        assert_eq!(found.len(), 1, "never made again beside it");
        let (id, folder, el) = found[0];
        kept(el);
        assert_eq!(folder, &errands, "in Errands now");
        assert_ne!(id, "T1", "under the id Exchange gave it there");
        assert_eq!(el.child("Body").map(|b| b.text.as_str()), Some("<b>Due</b> on Mondays"), "its notes not written over");
        let pushed = second.pushed_tasks.first().expect("moved");
        assert_eq!((pushed.href.clone(), pushed.list.as_str()), (format!("task:{id}"), errands_list.as_str()));
    }
    // Errands, read by its changes (its state kept, the task moved there already in it here),
    // gives the task once: under the id it has there, not also under the one it had before.
    let listed: Vec<String> = second.tasks.clone().unwrap().iter().filter(|t| t.task.subject == "Weekly report").map(|t| t.href.clone()).collect();
    assert_eq!(listed, [second.pushed_tasks[0].href.clone()], "once, as it is there");
    assert!(second.tasks.clone().unwrap().iter().any(|t| t.list == errands_list && t.task.subject == "Weekly report"));

    // Changed and moved back at once: the change written, then the item moved.
    let there = second.pushed_tasks[0].clone();
    let mut back = there.clone();
    back.list = String::new();
    back.task.importance = 1;
    back.dirty = true;
    let mut pim = Pim { tasks: vec![back], task_lists: second.task_lists.clone().unwrap(), ..Default::default() };
    pim.task_moves.insert(there.href.clone(), errands_list.clone());
    let third = crate::ews_pim::sync(&c, &pim, 1_792_000_200).unwrap();
    assert!(third.errors.is_empty(), "{:?}", third.errors);
    let data = server.data.lock().unwrap();
    let (_, folder, el) = data.pim.iter().find(|(_, _, el)| el.text_of("Subject") == Some("Weekly report")).expect("there");
    assert_eq!((folder, el.text_of("Importance")), (&tasks, Some("High")));
    assert!(el.child("Recurrence").is_some() && el.child("Attachments").is_some(), "still all of it");
}
