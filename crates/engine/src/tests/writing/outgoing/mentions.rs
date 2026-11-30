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
    // The HTML carries the link; the plain text has `@Jean Alic <mailto:…>`, as Outlook writes it.
    let (text, html, _) = c.bodies();
    assert_eq!(text, "Salut @Jean Alic <mailto:jean@x.example>, cordialement");
    let html = html.expect("the mention makes it formatted");
    assert!(html.contains(" href=\"mailto:jean@x.example\""), "{html}");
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

/// What the sample account filed in Sent last.
fn last_sent(s: &Session) -> Vec<u8> {
    let store = s.store.clone().unwrap();
    let sent = s.account("sample").and_then(|a| a.folder(quatrelle_model::FolderRole::Sent)).map(|f| f.path.clone()).unwrap();
    let st = store.load_folder("sample", &sent).unwrap();
    let newest = st.messages.iter().max_by_key(|m| m.key.uid).unwrap();
    store.read_body(&newest.key).unwrap()
}

/// The ids of the mentions in `html`, each with the address its link goes to, in order: the
/// `<a` tags whose first attribute is `id="OWAAM…"`.
fn mention_ids(html: &str) -> Vec<(String, String)> {
    html.match_indices("<a id=\"")
        .filter_map(|(at, m)| {
            let rest = html.get(at + m.len()..)?;
            let (id, rest) = rest.split_once('"')?;
            let addr = rest.strip_prefix(" href=\"mailto:")?.split_once('"')?.0;
            Some((id.to_string(), addr.to_string()))
        })
        .collect()
}

/// A message to Jean and Zoe mentioning them both, Jean twice, sent from the sample account:
/// its source.
fn send_mentions(s: &mut Session) -> Vec<u8> {
    let body = "Salut @jea\nVoir @zo\nPuis @jea";
    composing(s, body);
    s.run("compose.update", &json!({"subject": "Revue"})).unwrap();
    s.run("compose.mention", &json!({"email": "jean@x.example", "name": "Jean Alic", "at": at_of(body, "@jea")})).unwrap();
    let body = s.compose.as_ref().unwrap().body.clone();
    s.run("compose.mention", &json!({"email": "zoe@studio.example", "name": "Zoe Park", "at": at_of(&body, "@zo")})).unwrap();
    let body = s.compose.as_ref().unwrap().body.clone();
    let at = body.rfind("@jea").map(|b| body[..b].chars().count() + 4).unwrap();
    s.run("compose.mention", &json!({"email": "jean@x.example", "name": "Jean Alic", "at": at})).unwrap();
    assert_eq!(s.compose.as_ref().unwrap().body, "Salut @Jean Alic\nVoir @Zoe Park\nPuis @Jean Alic");
    s.run("compose.send", &json!({})).unwrap();
    last_sent(s)
}

#[test]
fn a_mention_goes_out_as_outlook_writes_it_with_an_id_of_its_own() {
    let mut s = sample_session("mention-ids");
    let raw = send_mentions(&mut s);
    let html = quatrelle_mime::html_body(&raw).expect("HTML goes out");
    let ids = mention_ids(&html);
    let addrs: Vec<&str> = ids.iter().map(|(_, a)| a.as_str()).collect();
    assert_eq!(addrs, ["jean@x.example", "zoe@studio.example", "jean@x.example"], "{html}");
    let well_formed =
        |id: &str| id.strip_prefix("OWAAM").is_some_and(|h| h.len() == 32 && h.bytes().all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b)));
    assert!(ids.iter().all(|(id, _)| well_formed(id)), "{ids:?}");
    let mut once: Vec<&str> = ids.iter().map(|(id, _)| id.as_str()).collect();
    once.sort_unstable();
    once.dedup();
    assert_eq!(once.len(), 3, "each mention its own id: {ids:?}");
    // The mention isn't underlined: its text is in a span saying so.
    assert!(html.contains(";text-decoration:none\">@Zoe Park</span></a>"), "{html}");
    // The plain text: the name, then the address.
    let source = String::from_utf8_lossy(&raw);
    assert!(source.contains("Voir @Zoe Park <mailto:zoe@studio.example>"), "{source}");
    // Another message, other ids: they're drawn at random.
    let again = mention_ids(&quatrelle_mime::html_body(&send_mentions(&mut s)).unwrap_or_default());
    assert_eq!(again.len(), 3);
    assert!(again.iter().all(|(id, _)| !once.contains(&id.as_str())), "{again:?} / {once:?}");
    done(s);
}

#[test]
fn a_mention_in_the_subject_is_plain_text_and_adds_the_recipient_once() {
    let mut s = sample_session("mention-subject");
    composing(&mut s, "Bonjour");
    s.run("compose.update", &json!({"subject": "Revue pour @jea"})).unwrap();
    let out = s
        .run("compose.mention", &json!({"email": "jean@x.example", "name": "Jean Alic", "at": at_of("Revue pour @jea", "@jea"), "field": "subject"}))
        .unwrap();
    let c = s.compose.as_ref().unwrap();
    assert_eq!(c.subject, "Revue pour @Jean Alic");
    assert_eq!(out["at"], "Revue pour @Jean Alic".chars().count());
    assert_eq!(c.body, "Bonjour", "the text is left alone");
    assert!(c.to.contains("Jean Alic <jean@x.example>"), "to: {}", c.to);
    // The same person again: To keeps one entry; someone known by their address alone is
    // `@address`.
    s.run("compose.update", &json!({"subject": "Revue pour @Jean Alic et @j"})).unwrap();
    s.run("compose.mention", &json!({"email": "JEAN@x.example", "name": "Jean Alic", "field": "subject"})).unwrap();
    s.run("compose.update", &json!({"subject": "Revue pour @Jean Alic et @Jean Alic, @z"})).unwrap();
    s.run("compose.mention", &json!({"email": "zed@y.example", "name": "zed@y.example", "field": "subject"})).unwrap();
    let c = s.compose.as_ref().unwrap();
    assert_eq!(c.subject, "Revue pour @Jean Alic et @Jean Alic, @zed@y.example");
    assert_eq!(c.to.to_lowercase().matches("jean@x.example").count(), 1, "to: {}", c.to);
    assert!(c.to.contains("zed@y.example"), "to: {}", c.to);
    // No `@…` there, or another field: refused, nothing changed.
    assert!(s.run("compose.mention", &json!({"email": "jean@x.example", "name": "Jean", "at": 2, "field": "subject"})).is_err());
    assert!(s.run("compose.mention", &json!({"email": "jean@x.example", "name": "Jean", "field": "cc"})).is_err());
    assert_eq!(s.compose.as_ref().unwrap().subject, "Revue pour @Jean Alic et @Jean Alic, @zed@y.example");
    done(s);
}
