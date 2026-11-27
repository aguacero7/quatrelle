// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Engine tests: the list arranged by its categories, its type, its account and its importance,
//! under their headings; the headings collapsed and expanded, their mail hidden and skipped; the
//! table's columns and a conversation's list, shown or not.

use super::*;
use crate::model::Flags;
use crate::session::{Row, View};

fn inbox(uid: u32) -> Summary {
    Summary {
        key: MessageKey { account: "a".into(), folder: "INBOX".into(), validity: 1, uid },
        date: NOW - i64::from(uid) * 60,
        ..Default::default()
    }
}

fn tagged(uid: u32, keywords: &[&str]) -> Summary {
    Summary { flags: Flags { keywords: keywords.iter().map(|k| k.to_string()).collect(), ..Default::default() }, ..inbox(uid) }
}

/// A session showing an Inbox: 1 Work, 2 Important and Work, 3 nothing, 4 Important and of high
/// importance, 5 a meeting request of low importance, 6 a report it wasn't delivered.
fn showing() -> Session {
    let mut five = inbox(5);
    five.importance = -1;
    five.kind = MessageKind::MeetingRequest;
    let mut six = inbox(6);
    six.kind = MessageKind::NotDelivered;
    let mut four = tagged(4, &["$label1"]);
    four.importance = 1;
    let messages = [tagged(1, &["$label2"]), tagged(2, &["$label1", "$label2"]), inbox(3), four, five, six];
    let mut s = Session::open(Some(quatrelle_store::Store::memory()), quatrelle_model::dates::Clock::new(NOW, 0));
    s.cache.insert(
        ("a".into(), "INBOX".into()),
        quatrelle_store::FolderState { validity: 1, messages: messages.into_iter().map(Arc::new).collect(), ..Default::default() },
    );
    s.open_view(View::Folder { account: "a".into(), folder: "INBOX".into() });
    s
}

/// The rows as words: each heading after a #, each message by its number.
fn laid_out(s: &Session) -> Vec<String> {
    s.rows()
        .iter()
        .map(|r| match r {
            Row::Header(h) => format!("# {h}"),
            Row::Group(g) => format!("# {g}"),
            Row::Message { index, .. } => s.list.get(*index).map_or("?".into(), |m| m.key.uid.to_string()),
        })
        .collect()
}

fn words(w: &[&str]) -> Vec<String> {
    w.iter().map(|w| w.to_string()).collect()
}

/// By categories (their names in the user's order, A to Z, mail without one first), by importance
/// (high first), by type (mail, meetings, reports) and by account, each under its headings; the
/// other way round when reversed; a category put on a message moves it as building the list again
/// would.
#[test]
fn arranged_by_categories_type_account_and_importance() {
    let mut s = showing();
    s.run("view.arrange", &json!({"by": "categories"})).unwrap();
    assert_eq!(laid_out(&s), words(&["# No category", "3", "5", "6", "# Important", "4", "# Important, Work", "2", "# Work", "1"]));
    s.run("view.arrange", &json!({"by": "importance"})).unwrap();
    assert_eq!(laid_out(&s), words(&["# High importance", "4", "# Normal importance", "1", "2", "3", "6", "# Low importance", "5"]));
    s.run("view.reverseSort", &json!({})).unwrap();
    assert_eq!(laid_out(&s), words(&["# Low importance", "5", "# Normal importance", "1", "2", "3", "6", "# High importance", "4"]));
    s.run("view.arrange", &json!({"by": "type"})).unwrap();
    assert!(!s.prefs.reverse_sort, "a new arrangement starts in its own order");
    assert_eq!(laid_out(&s), words(&["# Mail", "1", "2", "3", "4", "# Meetings", "5", "# Delivery reports", "6"]));
    // No account set up for `a`: its id names it.
    s.run("view.arrange", &json!({"by": "account"})).unwrap();
    assert_eq!(laid_out(&s), words(&["# a", "1", "2", "3", "4", "5", "6"]));
    // Work put on 3, arranged by categories: it goes under Work, as the list built again has it.
    s.run("view.arrange", &json!({"by": "categories"})).unwrap();
    let k3 = inbox(3).key;
    s.apply_op("a", Op::SetKeyword { keys: vec![k3], keyword: "$label2".into(), on: true, name: None });
    let patched = laid_out(&s);
    assert_eq!(patched, words(&["# No category", "5", "6", "# Important", "4", "# Important, Work", "2", "# Work", "1", "3"]));
    s.refresh_list();
    assert_eq!(laid_out(&s), patched);
    // Every code is taken; another is refused, saying which there are.
    for a in Arrange::ALL {
        assert_eq!(s.run("view.arrange", &json!({"by": a.code()})).unwrap()["by"], a.code());
    }
    let Err(e) = s.run("view.arrange", &json!({"by": "colour"})) else { panic!("refused") };
    assert!(e.to_string().contains("importance"), "{e}");
}

/// A heading collapsed hides its mail (Down skips it), expanded shows it again; every heading
/// collapsed leaves the headings alone, one expanded among them shows its own; the heading a
/// hidden message is under is still known; another arrangement starts with all of them expanded;
/// pinned mail collapses too.
#[test]
fn headings_collapse_and_expand() {
    let mut s = showing();
    s.run("view.arrange", &json!({"by": "importance"})).unwrap();
    assert!(!s.any_heading_collapsed());
    let r = s.run("list.collapse", &json!({"heading": "Normal importance"})).unwrap();
    assert_eq!(r["collapsed"], true);
    assert_eq!(laid_out(&s), words(&["# High importance", "4", "# Normal importance", "# Low importance", "5"]));
    assert!(s.heading_collapsed("Normal importance") && s.any_heading_collapsed());
    assert_eq!(s.row_keys().iter().map(|k| k.uid).collect::<Vec<_>>(), vec![4, 5]);
    s.run("list.first", &json!({})).unwrap();
    s.run("list.next", &json!({})).unwrap();
    assert_eq!(s.focus.as_ref().map(|k| k.uid), Some(5), "Down skips the mail hidden");
    assert_eq!(s.heading_of(&inbox(1).key).as_deref(), Some("Normal importance"), "hidden, its heading is known");
    // The same again: expanded.
    assert_eq!(s.run("list.collapse", &json!({"heading": "Normal importance"})).unwrap()["collapsed"], false);
    assert_eq!(laid_out(&s).len(), 9);
    // Every heading, then one of them shown again.
    s.run("list.collapse", &json!({})).unwrap();
    assert_eq!(laid_out(&s), words(&["# High importance", "# Normal importance", "# Low importance"]));
    s.run("list.collapse", &json!({"heading": "Low importance", "collapsed": false})).unwrap();
    assert_eq!(laid_out(&s), words(&["# High importance", "# Normal importance", "# Low importance", "5"]));
    s.run("list.collapse", &json!({"collapsed": false})).unwrap();
    assert!(!s.any_heading_collapsed());
    // Another arrangement: its headings start expanded.
    s.run("list.collapse", &json!({})).unwrap();
    s.run("view.arrange", &json!({"by": "type"})).unwrap();
    assert!(!s.any_heading_collapsed());
    assert_eq!(laid_out(&s).len(), 9);
    // Pinned mail: its heading stays, its mail goes.
    s.apply_op("a", Op::SetKeyword { keys: vec![inbox(2).key], keyword: quatrelle_model::PINNED.into(), on: true, name: None });
    assert_eq!(laid_out(&s).get(..2), Some(&words(&["# Pinned", "2"])[..]));
    assert_eq!(s.heading_of(&inbox(2).key).as_deref(), Some("Pinned"));
    s.run("list.collapse", &json!({"heading": "Pinned"})).unwrap();
    assert_eq!(laid_out(&s), words(&["# Pinned", "# Mail", "1", "3", "4", "# Meetings", "5", "# Delivery reports", "6"]));
    // What isn't a heading's text is refused.
    for bad in [json!({"heading": ""}), json!({"heading": "  "}), json!({"heading": 5}), json!({"heading": "x".repeat(600)})] {
        assert!(s.run("list.collapse", &bad).is_err(), "{bad}");
    }
}

/// The table's columns left out and shown again, by their names; the others refused. A
/// conversation's list shown unfolded, and folded again.
#[test]
fn columns_and_the_conversations_list_are_switched() {
    let mut s = showing();
    assert_eq!(s.run("view.column", &json!({"name": "size"})).unwrap()["on"], false);
    assert!(s.prefs.hidden_columns.contains("size"));
    assert_eq!(s.run("view.column", &json!({"name": "size", "on": false})).unwrap()["on"], false, "stays left out");
    assert_eq!(s.run("view.column", &json!({"name": "size"})).unwrap()["on"], true);
    assert!(s.prefs.hidden_columns.is_empty());
    for name in crate::session::LIST_COLUMNS {
        s.run("view.column", &json!({"name": name, "on": false})).unwrap();
    }
    assert_eq!(s.prefs.hidden_columns.len(), crate::session::LIST_COLUMNS.len());
    for bad in [json!({"name": "subject"}), json!({"name": "from"}), json!({}), json!({"name": 3})] {
        assert!(s.run("view.column", &bad).is_err(), "{bad}");
    }
    assert!(!s.prefs.expand_conversation);
    assert_eq!(s.run("view.expandConversation", &json!({})).unwrap()["on"], true);
    assert_eq!(s.run("view.expandConversation", &json!({"on": false})).unwrap()["on"], false);
}
