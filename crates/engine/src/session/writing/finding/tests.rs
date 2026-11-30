// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Find and Replace in a message being written: forward and back and on from the other end,
//! capitals and whole words, the look kept by a replacement, Replace All and the step that puts
//! it all back, the original's blocks under a reply, the subject, tables left alone, and the
//! commands with what a stranger could send them.

use serde_json::{Value, json};

use super::*;
use crate::{CmdError, Session};

const NOW: i64 = 1_791_979_200;

fn written(body: &str) -> Compose {
    let mut c = Compose { id: 7, account: "sample".into(), subject: "Plan for the launch".into(), ..Default::default() };
    c.set_text(body.to_string());
    c
}

fn look(text: &str) -> Finding {
    Finding::new(text, false, false).unwrap()
}

fn at(block: usize, at: usize) -> QuotePoint {
    QuotePoint { block, at }
}

/// The text of `c`'s find `f`.
fn text_of(c: &Compose, f: &Found) -> String {
    let (text, _) = c.find_text(f.within, f.block).unwrap();
    text.chars().skip(f.range.start).take(f.range.len()).collect()
}

/// A reply under which the original, written in HTML, is kept as it came: two blocks of text
/// (a table's two cells) after a paragraph.
fn with_quote() -> Compose {
    let raw = b"From: Morgan Lee <morgan@mill.example>\r\nTo: riley@studio.example\r\nSubject: Launch\r\n\
MIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
<html><body><p>The launch is on Friday.</p><table><tr><td>Launch room booked</td><td>Ask Sam about the launch</td></tr></table></body></html>\r\n";
    let parsed = mime::parse(raw).unwrap();
    let html = "<html><body><p>The launch is on Friday.</p><table><tr><td>Launch room booked</td><td>Ask Sam about the launch</td></tr></table></body></html>";
    let q = Quote::of(MessageKey::default(), Arc::new(parsed.clone()), &parsed, &[], html).expect("kept as it came");
    let mut c = written("Thanks, see you at the launch.\n");
    c.quote = Some(Arc::new(q));
    c
}

/// Next goes on through the text from where it is, round from the end, saying so; Previous goes
/// back the same way. Capitals don't count unless asked, accents always do; whole words leave out
/// a word inside a longer one.
#[test]
fn finds_go_forward_and_back_and_round() {
    let c = written("Launch the launch; relaunch at lunch. LAUNCH!\nlaunché");
    let f = look("launch");
    let first = c.find(&f, FindIn::Body, at(0, 0), false).unwrap();
    assert_eq!((first.range.clone(), first.wrapped), (0..6, false));
    let second = c.find(&f, FindIn::Body, at(0, first.range.end), false).unwrap();
    assert_eq!(second.range, 11..17);
    let mut all = vec![first.range.clone()];
    let mut from = at(0, first.range.end);
    loop {
        let next = c.find(&f, FindIn::Body, from, false).unwrap();
        if next.wrapped {
            assert_eq!(next.range, 0..6, "round from the end to the first");
            break;
        }
        all.push(next.range.clone());
        from = at(0, next.range.end);
    }
    // "relaunch" holds one, "LAUNCH" is one, "launché" too (the é after it is a letter of its own).
    assert_eq!(all.len(), 5, "{all:?}");
    let back = c.find(&f, FindIn::Body, at(0, 11), true).unwrap();
    assert_eq!((back.range, back.wrapped), (0..6, false));
    let round = c.find(&f, FindIn::Body, at(0, 0), true).unwrap();
    assert!(round.wrapped && text_of(&c, &round) == "launch", "back round from the start to the last");
    // Capitals count when asked.
    let exact = Finding::new("LAUNCH", true, false).unwrap();
    let only = c.find(&exact, FindIn::Body, at(0, 0), false).unwrap();
    assert_eq!(text_of(&c, &only), "LAUNCH");
    assert!(c.find(&exact, FindIn::Body, at(0, only.range.end), false).unwrap().wrapped, "the only one");
    // Whole words: not inside relaunch nor launché.
    let whole = Finding::new("launch", false, true).unwrap();
    let mut n = 0;
    let mut from = at(0, 0);
    while let Some(next) = c.find(&whole, FindIn::Body, from, false).filter(|f| !f.wrapped) {
        assert!(c.is_find(&whole, FindIn::Body, 0, &next.range));
        n += 1;
        from = at(0, next.range.end);
    }
    assert_eq!(n, 3);
    // Accents count: "lunché" isn't "lunche".
    assert!(c.find(&look("lunche"), FindIn::Body, at(0, 0), false).is_none());
    assert!(c.find(&look("nowhere"), FindIn::Body, at(0, 0), false).is_none(), "not found: nothing");
}

/// A replacement takes the look of the text it replaces (bold stays bold, a link stays a link);
/// the paragraphs keep theirs. Replace only replaces what is a find.
#[test]
fn a_replacement_keeps_the_look_of_what_it_replaces() {
    let (text, styles) = mime::rich::from_markup("Book the **room** now.\n\n- see the *room* plan");
    let mut c = Compose { id: 3, body: text, styles, ..Default::default() };
    let f = look("room");
    let found = c.find(&f, FindIn::Body, at(0, 0), false).unwrap();
    assert!(c.styles.style(found.range.start).bold);
    assert!(c.replace_find(&f, FindIn::Body, 0, 0..4, "hall").is_none(), "not a find: nothing changes");
    let end = c.replace_find(&f, FindIn::Body, 0, found.range.clone(), "big hall").unwrap();
    assert_eq!(end, at(0, found.range.start + 8));
    assert!(c.body.starts_with("Book the big hall now."), "{}", c.body);
    assert!((found.range.start..end.at).all(|i| c.styles.style(i).bold), "bold, as what it replaced");
    assert!(!c.styles.style(end.at).bold);
    let second = c.find(&f, FindIn::Body, end, false).unwrap();
    assert!(c.styles.style(second.range.start).italic);
    let line = c.body.split('\n').position(|l| l.contains("see the")).unwrap();
    let list = c.styles.para(line).list;
    assert_ne!(list, mime::rich::List::None);
    c.replace_find(&f, FindIn::Body, 0, second.range.clone(), "hall").unwrap();
    assert!(c.body.ends_with("see the hall plan"), "{}", c.body);
    assert!(c.styles.style(second.range.start).italic && c.styles.style(second.range.start + 3).italic);
    assert_eq!(c.styles.para(line).list, list, "the list item stays one");
    // Taken out altogether.
    let f = look("big ");
    let found = c.find(&f, FindIn::Body, at(0, 0), false).unwrap();
    c.replace_find(&f, FindIn::Body, 0, found.range, "").unwrap();
    assert!(c.body.starts_with("Book the hall now."), "{}", c.body);
    assert_eq!(c.styles.chars.len(), c.body.chars().count());
}

/// Replace All replaces every find, in the text and the original's blocks under it, and says
/// how many; the message as it was before is one step to put back, whole.
#[test]
fn replace_all_replaces_everywhere_and_is_put_back_in_one_step() {
    let mut c = with_quote();
    let blocks = c.selectable_blocks();
    assert!(blocks.len() >= 2, "the text and the original's blocks: {blocks:?}");
    let f = look("launch");
    // Found in the blocks too, in reading order.
    let mut seen = Vec::new();
    let mut from = at(0, 0);
    while let Some(next) = c.find(&f, FindIn::Body, from, false).filter(|f| !f.wrapped) {
        seen.push(next.block);
        from = at(next.block, next.range.end);
    }
    assert!(seen.len() == 4 && seen.windows(2).all(|w| w[0] <= w[1]) && seen.iter().any(|b| *b > 0), "{seen:?}");
    let before = c.written();
    let (n, more) = c.replace_all(&f, FindIn::Body, "opening");
    assert_eq!((n, more), (4, false));
    assert!(c.body.contains("see you at the opening."), "{}", c.body);
    let q = c.quote.clone().unwrap();
    let cells: Vec<String> = (0..q.cells()).filter_map(|n| q.cell(n)).map(|(t, _)| t).collect();
    assert!(cells.iter().any(|t| t.contains("opening room booked")) && cells.iter().any(|t| t.contains("about the opening")), "{cells:?}");
    assert!(c.bodies().1.unwrap_or_default().contains("opening room booked"), "the original goes out changed");
    assert!(c.find(&f, FindIn::Body, at(0, 0), false).is_none());
    // Put back in one step, as the editor's undo does.
    let after = c.written();
    c.set_written(before.clone());
    assert!(c.is_written(&before) && !c.is_written(&after));
    assert_eq!(c.find(&f, FindIn::Body, at(0, 0), false).map(|f| f.block), Some(0));
    assert_eq!(c.replace_all(&look("nowhere"), FindIn::Body, "x"), (0, false));
}

/// Replace All stops at its bound and says there were more; a replacement that holds what's
/// looked for isn't looked at again.
#[test]
fn replace_all_is_bounded() {
    let mut c = written(&"ab ".repeat(REPLACE_ALL_MAX + 5));
    let (n, more) = c.replace_all(&look("ab"), FindIn::Body, "abab");
    assert_eq!((n, more), (REPLACE_ALL_MAX, true));
    assert_eq!(c.body.matches("abab").count(), REPLACE_ALL_MAX);
    assert_eq!(c.styles.chars.len(), c.body.chars().count());
    // As whole words: the five left, not those inside the replacements.
    let (n, more) = c.replace_all(&Finding::new("ab", false, true).unwrap(), FindIn::Body, "x");
    assert!(n == 5 && !more, "{n}");
    assert!(c.body.ends_with("abab x x x x x "));
}

/// The subject is looked through on its own when the cursor is in it; a table pasted into the
/// text is never found nor changed.
#[test]
fn the_subject_alone_and_tables_left_alone() {
    let mut c = written("The plan\nPlan B\n");
    let f = look("plan");
    let s = c.find(&f, FindIn::Subject, at(0, 0), false).unwrap();
    assert_eq!((s.within, s.block, s.range.clone()), (FindIn::Subject, 0, 0..4));
    assert!(c.find(&f, FindIn::Subject, at(0, s.range.end), false).unwrap().wrapped, "the subject's only one");
    c.replace_find(&f, FindIn::Subject, 0, s.range, "Schedule").unwrap();
    assert_eq!(c.subject, "Schedule for the launch");
    assert_eq!(c.body, "The plan\nPlan B\n", "the text left as it was");
    assert_eq!(c.replace_all(&f, FindIn::Subject, "x"), (0, false));
    // A table's text stands for it in the text: never found.
    c.tables.push(mime::PastedTable { text: "Plan B".into(), ..Default::default() });
    assert_eq!(c.table_places().len(), 1);
    let (n, _) = c.replace_all(&f, FindIn::Body, "Idea");
    assert_eq!(n, 1);
    assert_eq!(c.body, "The Idea\nPlan B\n");
    assert!(!c.is_find(&f, FindIn::Body, 0, &(9..13)));
}

/// What can be looked for: one line, not empty, not too long, no mark standing for something.
#[test]
fn what_can_be_looked_for() {
    assert!(Finding::new("", false, false).is_err());
    assert!(Finding::new(&"a".repeat(FIND_MAX), false, false).is_ok());
    assert!(Finding::new(&"a".repeat(FIND_MAX + 1), false, false).is_err());
    for bad in ["two\nlines", "a\rb", "\u{FFFC}", "sig\u{E005}", "rule\u{E002}"] {
        assert!(Finding::new(bad, false, false).is_err(), "{bad:?}");
        assert!(find_text_problem(bad, true).is_some(), "{bad:?}");
    }
    assert!(find_text_problem("", true).is_none(), "a replacement may be empty");
    assert!(Finding::new("a\tb", true, true).is_ok());
    // A mark can't be put in by Replace either.
    let mut c = written("one two");
    let f = look("two");
    assert!(c.replace_find(&f, FindIn::Body, 0, 4..7, "\u{FFFC}").is_none());
    assert_eq!(c.replace_all(&f, FindIn::Body, "x\ny"), (0, false));
    assert_eq!(c.body, "one two");
}

fn session_writing(body: &str) -> Session {
    let mut s = Session::open(None, quatrelle_model::dates::Clock::new(NOW, 0));
    s.compose = Some(written(body));
    s
}

fn run(s: &mut Session, id: &str, v: Value) -> Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e:?}"))
}

/// The commands: compose.find answers where the find is, compose.replace replaces what's
/// selected when it's a find and answers the next, compose.replaceAll how many; params a stranger
/// could send are refused, not acted on.
#[test]
fn the_commands_find_and_replace() {
    let mut s = session_writing("Ship it Monday. Monday is fine. monday?");
    let found = run(&mut s, "compose.find", json!({"text": "monday", "matchCase": true}));
    assert_eq!(found, json!({"found": true, "field": "body", "block": 0, "from": 32, "to": 38, "wrapped": false}));
    let back = run(&mut s, "compose.find", json!({"text": "Monday", "at": 16, "back": true}));
    assert_eq!((back["from"].as_u64(), back["wrapped"].as_bool()), (Some(8), Some(false)));
    let whole = run(&mut s, "compose.find", json!({"text": "Mon", "wholeWord": true}));
    assert_eq!(whole, json!({"found": false}));
    let subject = run(&mut s, "compose.find", json!({"text": "LAUNCH", "field": "subject"}));
    assert_eq!((subject["field"].as_str(), subject["from"].as_u64()), (Some("subject"), Some(13)));
    // Replace: the selection when it's a find, then the next one.
    let r = run(&mut s, "compose.replace", json!({"text": "monday", "with": "Tuesday", "from": 8, "to": 14}));
    assert_eq!((r["replaced"].as_bool(), r["from"].as_u64()), (Some(true), Some(17)));
    assert!(s.compose.as_ref().unwrap().body.starts_with("Ship it Tuesday. Monday"));
    let r = run(&mut s, "compose.replace", json!({"text": "monday", "with": "Tuesday", "from": 0, "to": 4}));
    assert_eq!((r["replaced"].as_bool(), r["from"].as_u64()), (Some(false), Some(17)), "not a find: the next is found");
    let all = run(&mut s, "compose.replaceAll", json!({"text": "monday", "with": "Tuesday"}));
    assert_eq!(all, json!({"replaced": 2, "more": false}));
    assert_eq!(s.compose.as_ref().unwrap().body, "Ship it Tuesday. Tuesday is fine. Tuesday?");
    let all = run(&mut s, "compose.replaceAll", json!({"text": "Plan", "with": "Map", "field": "subject"}));
    assert_eq!(all["replaced"].as_u64(), Some(1));
    assert_eq!(s.compose.as_ref().unwrap().subject, "Map for the launch");
    // Refused: nothing to look for, too long, two lines, a mark, a field that isn't one.
    let long = "x".repeat(FIND_MAX + 1);
    for bad in [
        json!({}),
        json!({"text": ""}),
        json!({"text": long.as_str()}),
        json!({"text": "a\nb"}),
        json!({"text": "Tuesday", "field": "to"}),
        json!({"text": 5}),
    ] {
        assert!(matches!(s.run("compose.find", &bad), Err(CmdError::Params(_))), "{bad}");
    }
    for bad in [json!({"text": "Tuesday"}), json!({"text": "Tuesday", "with": "a\u{FFFC}"}), json!({"text": "Tuesday", "with": long.as_str()})] {
        assert!(matches!(s.run("compose.replaceAll", &bad), Err(CmdError::Params(_))), "{bad}");
        assert!(matches!(s.run("compose.replace", &bad), Err(CmdError::Params(_))), "{bad}");
    }
    // Places past the end, or the wrong way round, find from where they can.
    let odd = run(&mut s, "compose.find", json!({"text": "Tuesday", "block": 1e300, "at": -3}));
    assert_eq!(odd["found"].as_bool(), Some(true));
    let odd = run(&mut s, "compose.replace", json!({"text": "Tuesday", "with": "x", "from": 40, "to": 2}));
    assert_eq!(odd["replaced"].as_bool(), Some(false));
    assert_eq!(s.compose.as_ref().unwrap().body, "Ship it Tuesday. Tuesday is fine. Tuesday?");
    // Not while it's being sent; not with nothing being written.
    s.compose.as_mut().unwrap().sending = true;
    assert!(matches!(s.run("compose.replaceAll", &json!({"text": "Tuesday", "with": "x"})), Err(CmdError::Disabled(_))));
    assert!(matches!(s.run("compose.replace", &json!({"text": "Tuesday", "with": "x"})), Err(CmdError::Disabled(_))));
    s.compose = None;
    assert!(s.run("compose.find", &json!({"text": "Tuesday"})).is_err());
}
