// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Engine tests: a mention (`@…`) in a message being written — the command replaces the token
//! typed with `@Name` as a mailto link, adds the person to To once, and taking the mention out
//! doesn't take them out of To; the HTML carries the link and the plain text keeps `@Name`.

use super::*;

/// A new message with `body` written in it, and the cursor position `at` in it.
fn composing(s: &mut Session, body: &str) {
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"body": body})).unwrap();
}

fn at_of(body: &str, token: &str) -> usize {
    let at = body.find(token).unwrap_or_else(|| panic!("no {token} in {body}"));
    at + token.chars().count()
}

#[test]
fn a_mention_replaces_the_token_and_adds_the_recipient() {
    let mut s = sample_session("mention-insert");
    composing(&mut s, "Salut @jea, cordialement");
    let out =
        s.run("compose.mention", &json!({"email": "jean@x.example", "name": "Jean Alic", "at": at_of("Salut @jea, cordialement", "@jea")})).unwrap();
    let c = s.compose.as_ref().unwrap();
    assert_eq!(c.body, "Salut @Jean Alic, cordialement");
    assert_eq!(out["at"], 6 + "@Jean Alic".chars().count());
    assert!(c.to.contains("Jean Alic <jean@x.example>"), "to: {}", c.to);
    // The mention is a mailto link over `@Jean Alic`.
    let link = c.styles.style(6).link;
    assert_eq!(link.as_deref(), Some("mailto:jean@x.example"));
    assert_eq!(c.styles.style(6 + "@Jean Alic".chars().count() - 1).link.as_deref(), Some("mailto:jean@x.example"));
    assert_eq!(c.styles.style(5).link, None, "the space before isn't linked");
    // The HTML carries the link; the plain text keeps just `@Jean Alic`.
    let (text, html, _) = c.bodies();
    assert_eq!(text, "Salut @Jean Alic, cordialement");
    let html = html.expect("the mention makes it formatted");
    assert!(html.contains("<a href=\"mailto:jean@x.example\""), "{html}");
    assert!(html.contains("@Jean Alic"), "{html}");
    done(s);
}

#[test]
fn a_mention_adds_no_duplicate_and_stays_when_the_mention_goes() {
    let mut s = sample_session("mention-once");
    composing(&mut s, "Salut @jea et @j !");
    s.run("compose.mention", &json!({"email": "jean@x.example", "name": "Jean Alic", "at": at_of("Salut @jea et @j !", "@jea")})).unwrap();
    // The same person mentioned again: To keeps one entry.
    s.run("compose.mention", &json!({"email": "Jean@X.example", "name": "Jean Alic", "at": at_of("Salut @Jean Alic et @j !", "@j")})).unwrap();
    let c = s.compose.as_ref().unwrap();
    assert_eq!(c.body, "Salut @Jean Alic et @Jean Alic !");
    assert_eq!(c.to.matches("jean@x.example").count(), 1, "to: {}", c.to);
    // Already in Cc: not put in To.
    composing(&mut s, "Re @zo");
    s.run("compose.update", &json!({"cc": "Zoe Park <zoe@studio.example>"})).unwrap();
    s.run("compose.mention", &json!({"email": "zoe@studio.example", "name": "Zoe Park", "at": at_of("Re @zo", "@zo")})).unwrap();
    let c = s.compose.as_ref().unwrap();
    assert!(c.to.is_empty(), "to: {}", c.to);
    assert!(c.cc.contains("zoe@studio.example"));
    // Taking the mention out of the text leaves the recipient in To.
    composing(&mut s, "Salut @jea");
    s.run("compose.mention", &json!({"email": "jean@x.example", "name": "Jean Alic", "at": at_of("Salut @jea", "@jea")})).unwrap();
    s.run("compose.update", &json!({"body": "Salut"})).unwrap();
    let c = s.compose.as_ref().unwrap();
    assert_eq!(c.body, "Salut");
    assert!(c.to.contains("jean@x.example"), "to: {}", c.to);
    done(s);
}

#[test]
fn a_mention_command_refuses_what_isnt_a_token_or_an_address() {
    let mut s = sample_session("mention-junk");
    composing(&mut s, "Salut @jea");
    // No `@…` at that cursor.
    assert!(s.run("compose.mention", &json!({"email": "jean@x.example", "name": "Jean", "at": 2})).is_err());
    // Not an address.
    assert!(s.run("compose.mention", &json!({"email": "not-an-address", "name": "Jean", "at": at_of("Salut @jea", "@jea")})).is_err());
    // No name.
    assert!(s.run("compose.mention", &json!({"email": "jean@x.example", "name": "  ", "at": at_of("Salut @jea", "@jea")})).is_err());
    // A cursor far past the end is the end: still a token there, so it works.
    let out = s.run("compose.mention", &json!({"email": "jean@x.example", "name": "Jean Alic", "at": 999_999})).unwrap();
    assert_eq!(s.compose.as_ref().unwrap().body, "Salut @Jean Alic");
    assert_eq!(out["at"], 6 + "@Jean Alic".chars().count());
    done(s);
}
