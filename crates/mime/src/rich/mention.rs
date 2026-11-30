// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Mentions: `@Name` in a message's text, written as a `mailto:` link in its HTML, so the
//! recipient's mail program shows it as one. While writing, the `@…` being typed opens the same
//! list of people the To field offers; what is received is marked when it mentions the account's
//! own address.

/// Most characters looked back for the `@…` being typed.
const MAX_TYPED: usize = 64;
/// Most of the HTML scanned for a mention of the account (a mention sits near the top; the scan
/// is bounded whatever the message's size).
const SCAN_MAX: usize = 512 * 1024;
/// Most `<a` tags looked at.
const ANCHORS_MAX: usize = 10_000;

/// Whether `c` continues a word typed after an `@`.
fn word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '.' | '_' | '\'' | '-' | '+')
}

/// The `@…` being typed that ends at `cursor` (in characters): where the `@` stands, and the
/// text typed after it. `None` when the cursor isn't just after an `@` followed by at least one
/// letter — an email address being typed (`me@example.fr`) never opens the list, nor a bare `@`.
pub fn at_token(text: &str, cursor: usize) -> Option<(usize, &str)> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let n = chars.len();
    let cursor = cursor.min(n);
    // The word typed ending at the cursor, back at most MAX_TYPED characters.
    let mut start = cursor;
    let mut letters = 0usize;
    while start > 0 && cursor - start < MAX_TYPED {
        let c = chars[start - 1].1;
        if !word_char(c) {
            break;
        }
        if c.is_alphabetic() {
            letters += 1;
        }
        start -= 1;
    }
    if letters == 0 || start == 0 || chars[start - 1].1 != '@' {
        return None;
    }
    // `moi@exemple.fr`: the `@` is inside a word (an address being typed), not a mention's.
    if start >= 2 && (word_char(chars[start - 2].1) || chars[start - 2].1 == '@') {
        return None;
    }
    let at = start - 1;
    let from = chars[at].0 + chars[at].1.len_utf8();
    let to = chars.get(cursor).map_or(text.len(), |(b, _)| *b);
    Some((at, text.get(from..to)?))
}

/// The `mailto:` link a mention of `email` carries in the message's HTML.
pub fn mailto(email: &str) -> String {
    format!("mailto:{}", email.trim())
}

/// Whether the stretch of text `run` with `link` is a mention: an `@…` linked to a `mailto:`
/// address. The plain-text twin of a message keeps a mention as its `@Name` alone.
pub fn is_mention_run(run: &str, link: &str) -> bool {
    let l = link.trim();
    run.starts_with('@') && l.len() > 7 && l.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("mailto:"))
}

/// Whether the HTML `html` mentions one of `own` (the account's addresses, any case): an
/// `<a href="mailto:…">` to one of them, as a mention is written. Bounded: the scan stops at
/// [`SCAN_MAX`] bytes and [`ANCHORS_MAX`] links.
pub fn mentions_own(html: &str, own: &[String]) -> bool {
    if own.iter().all(|o| o.trim().is_empty()) {
        return false;
    }
    let hay = html.get(..SCAN_MAX).unwrap_or(html).to_ascii_lowercase();
    let mut at = 0usize;
    let mut anchors = 0usize;
    while let Some(i) = hay[at..].find("<a") {
        at += i + 2;
        anchors += 1;
        if anchors > ANCHORS_MAX {
            return false;
        }
        // A tag's attributes follow a space (or a newline); `<a>` alone has no link.
        if !hay[at..].starts_with(|c: char| c.is_whitespace()) {
            continue;
        }
        let Some(tag_end) = hay[at..].find('>') else { return false };
        let tag = &hay[at..at + tag_end];
        if let Some(h) = href_of(tag)
            && let Some(addr) = h.strip_prefix("mailto:")
        {
            let addr = addr.split('?').next().unwrap_or(addr).trim();
            if own.iter().any(|o| !o.trim().is_empty() && o.trim().eq_ignore_ascii_case(addr)) {
                return true;
            }
        }
        at += tag_end + 1;
    }
    false
}

/// The `href` value of an `<a …>` tag (already lowercased), quoted or not.
fn href_of(tag: &str) -> Option<&str> {
    let rest = tag.get(tag.find("href")? + 4..)?.trim_start();
    let rest = rest.strip_prefix('=')?.trim_start();
    let q = rest.chars().next()?;
    if q == '"' || q == '\'' {
        let v = rest.get(1..)?;
        Some(&v[..v.find(q)?])
    } else {
        Some(&rest[..rest.find([' ', '\t', '\n', '\r', '>']).unwrap_or(rest.len())])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rich::{Style, Styles, to_text};

    #[test]
    fn the_at_being_typed_is_found() {
        // `@` plus at least one letter, at a word's start.
        assert_eq!(at_token("Salut @je", 10), Some((6, "je")));
        assert_eq!(at_token("@a", 2), Some((0, "a")));
        assert_eq!(at_token(" @jean-2.", 9), Some((1, "jean-2.")));
        // A bare `@`, or digits alone, open nothing.
        assert_eq!(at_token("Salut @", 7), None);
        assert_eq!(at_token("@12", 3), None);
        // An email address being typed never opens the list.
        assert_eq!(at_token("moi@exemple.fr", 15), None);
        assert_eq!(at_token("a@b", 3), None);
        assert_eq!(at_token("@@a", 3), None);
        // Punctuation ends it: a space or a comma leaves the text as it is.
        assert_eq!(at_token("Salut @je,", 10), None);
        assert_eq!(at_token("Salut @je ", 10), None);
        // The cursor elsewhere in the text finds nothing.
        assert_eq!(at_token("Salut @je", 3), None);
        // Bounded: a very long word after the `@` is no token.
        let long = format!("@{}", "a".repeat(200));
        assert_eq!(at_token(&long, long.chars().count()), None);
        // The cursor past the end is the end.
        assert_eq!(at_token("hi @bo", 999), Some((3, "bo")));
    }

    #[test]
    fn a_mention_run_is_an_at_linked_to_its_address() {
        assert!(is_mention_run("@Jean Alic", "mailto:jean@x.example"));
        assert!(is_mention_run("@Jean", "MAILTO:jean@x.example "));
        assert!(!is_mention_run("Jean", "mailto:jean@x.example"));
        assert!(!is_mention_run("@Jean", "https://x.example/jean"));
        assert!(!is_mention_run("@Jean", "mailto:"));
    }

    #[test]
    fn the_html_of_a_received_message_is_scanned_for_a_mention_of_the_account() {
        let own = vec!["riley@studio.example".to_string(), "me@big.example".to_string()];
        assert!(mentions_own(r#"<p>Salut <a href="mailto:riley@studio.example">@Riley</a> !</p>"#, &own));
        // Any case, single quotes, an unquoted href, parameters after the address.
        assert!(mentions_own(r#"<A HREF='MAILTO:Me@Big.Example?subject=hi'>@Me</A>"#, &own));
        assert!(mentions_own(r#"<a href=mailto:riley@studio.example>@Riley</a>"#, &own));
        // A link to someone else, or no link at all, is no mention.
        assert!(!mentions_own(r#"<a href="mailto:zoe@studio.example">@Zoe</a>"#, &own));
        assert!(!mentions_own("<p>@Riley</p>", &own));
        assert!(!mentions_own("<p>hi</p>", &own));
        assert!(!mentions_own("<p>hi</p>", &[]));
        // Bounded: a big body and many links don't run away.
        let mut big = String::from("<p>hi</p>");
        for i in 0..20_000 {
            big.push_str(&format!(r#"<a href="mailto:x{i}@y.example">x</a>"#));
        }
        assert!(!mentions_own(&big, &own));
    }

    #[test]
    fn a_mention_in_the_plain_text_stays_its_at_name() {
        let text = "Salut @Jean Alic, à bientôt";
        let mut st = Styles::plain(text);
        st.restyle(text, 6..16, |s| Style { link: Some(mailto("jean@x.example")), ..s.clone() });
        assert_eq!(to_text(text, &st), "Salut @Jean Alic, à bientôt");
        // Another link is still written out after its text.
        let text = "See the site now";
        let mut st = Styles::plain(text);
        st.restyle(text, 4..12, |s| Style { link: Some("https://x.example".into()), ..s.clone() });
        assert_eq!(to_text(text, &st), "See the site <https://x.example> now");
    }
}
