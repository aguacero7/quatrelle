// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! Engine tests: a table pasted into a message (issue #268), by its command.

use super::*;

/// `compose.pasteHtml` pastes as the editor does: a table in HTML stays a table, and the message
/// goes with it; HTML with no table is its text.
#[test]
fn a_table_is_pasted_by_its_command() {
    let mut s = sample_session("paste-table");
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "ann@x.example", "subject": "Prices", "body": "Prices below"})).unwrap();
    let html = "<table><tr><td>Paper</td><td>12.50</td></tr><tr><td>Ink</td><td>8.00</td></tr></table>";
    let answer = s.run("compose.pasteHtml", &json!({"html": html})).unwrap();
    assert_eq!(answer["tables"], 1);
    let c = s.compose.clone().unwrap();
    assert_eq!(c.body, "Prices below\nPaper\t12.50\nInk\t8.00");
    assert!(c.bodies().1.is_some_and(|h| h.contains(quatrelle_mime::TABLE_CLASS)));
    let answer = s.run("compose.pasteHtml", &json!({"html": "<p>Thanks, <b>Riley</b></p>", "at": 0})).unwrap();
    assert_eq!((answer["at"].as_u64(), answer["tables"].as_u64()), (Some(13), Some(1)));
    assert!(s.compose.as_ref().unwrap().body.starts_with("Thanks, Riley"));
    assert!(s.run("compose.pasteHtml", &json!({})).is_err(), "html is needed");
}

/// A pasted table doesn't cost the account's HTML signature: the raw HTML goes where the
/// signature's text stands in the message, the table after it and all (issue #268).
#[test]
fn a_pasted_table_keeps_the_accounts_html_signature() {
    let mut s = sample_session("table-keeps-html-signature");
    let code = "<table><tr><td><b>Riley Moreno</b><br>Producer</td></tr></table>";
    s.run("account.setSignature", &json!({"account": "sample", "signature": "Riley Moreno\nProducer", "rawHtml": code})).unwrap();
    s.run("mail.new", &json!({})).unwrap();
    {
        // The signature as its text in the body (a draft read back has it so), not the mark.
        let c = s.compose.as_mut().unwrap();
        c.signature = "Riley Moreno\nProducer".into();
        c.set_text("Prices below\nRiley Moreno\nProducer".into());
    }
    // Pasted at the end, after the signature.
    let answer = s.run("compose.pasteHtml", &json!({"html": "<table><tr><td>Paper</td><td>12.50</td></tr></table>"})).unwrap();
    assert_eq!(answer["tables"], 1);
    s.run("compose.update", &json!({"to": "ann@x.example", "subject": "Prices"})).unwrap();
    s.run("compose.send", &json!({})).unwrap();
    let store = s.store.as_ref().unwrap();
    let sent = store.load_folder("sample", "Sent").unwrap();
    let m = sent.messages.iter().find(|m| m.subject == "Prices").expect("sent");
    let raw = store.read_body(&m.key).unwrap();
    let p = quatrelle_mime::parse(&raw).unwrap();
    assert!(p.had_html, "the message goes as HTML");
    let tables = p.layout.iter().filter(|b| matches!(b, quatrelle_mime::layout::Block::Table(_))).count();
    assert_eq!(tables, 2, "the pasted one and the signature's own, as HTML: {:?}", p.layout);
    assert!(p.text.contains("Riley Moreno") && p.text.contains("Paper\t12.50"), "{}", p.text);
}
