// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Mentions: `@Name` in a message's text, written in its HTML as Outlook writes one (a
//! `mailto:` link whose id starts with [`ID_PREFIX`], around a span that isn't underlined), so
//! the recipient's mail program, and Exchange, take it for one; the plain-text twin has
//! `@Name <mailto:address>`. While writing, the `@…` being typed opens the same list of people
//! the To field offers; what is received is marked when it mentions the account's own address
//! ([`mentions_own`], outside what it quotes).

mod received;
pub use received::mentions_own;

/// What the id of a mention's link starts with, as Outlook and Outlook on the web write it:
/// Exchange tells a mention from another link by it.
pub const ID_PREFIX: &str = "OWAAM";

/// Most characters looked back for the `@…` being typed.
const MAX_TYPED: usize = 64;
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

/// A mention as the HTML of a message going out writes it, as Outlook writes one: the link's
/// id first ([`MentionIds`]), then its `mailto:` address (`href`), around a span that isn't
/// underlined, in the run's look (`css`: its typeface first, the message's when it has none of
/// its own). `href` and `inner` are HTML already. The one place the form is written.
pub fn html(id: &str, href: &str, css: &[String], inner: &str) -> String {
    let mut style: Vec<&str> = css.iter().map(String::as_str).collect();
    style.push("text-decoration:none");
    format!("<a id=\"{id}\" href=\"{href}\"><span style=\"{}\">{inner}</span></a>", style.join(";"))
}

/// The ids of the mentions of one message going out: each [`ID_PREFIX`] and 32 upper-case
/// hexadecimal digits, drawn from the caller's randomness, never twice in the message.
#[derive(Clone, Debug)]
pub struct MentionIds {
    seed: [u64; 2],
    next: u64,
}

impl MentionIds {
    /// Ids drawn from `seed` (random bits the caller gives: the portable crates don't read the
    /// system's).
    pub fn new(seed: [u64; 2]) -> MentionIds {
        MentionIds { seed, next: 0 }
    }

    /// The next mention's id.
    pub fn next_id(&mut self) -> String {
        let n = self.next;
        self.next = self.next.wrapping_add(1);
        // `mix` is one to one: two mentions of a message never get the same low half.
        let lo = mix(self.seed[1].wrapping_add(n));
        let hi = mix(self.seed[0] ^ mix(n ^ 0x9E37_79B9_7F4A_7C15));
        format!("{ID_PREFIX}{hi:016X}{lo:016X}")
    }
}

/// SplitMix64's last steps: every bit of `z` stirred into every bit of the result, one to one.
fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Whether `link` (a `mailto:`, its parameters aside) goes to one of `own` (any case).
fn to_own(link: &str, own: &[String]) -> bool {
    let l = link.trim();
    let Some(addr) = l.get(..7).filter(|p| p.eq_ignore_ascii_case("mailto:")).and_then(|_| l.get(7..)) else { return false };
    let addr = addr.split('?').next().unwrap_or(addr).trim();
    !addr.is_empty() && own.iter().any(|o| o.trim().eq_ignore_ascii_case(addr))
}

/// Whether the text `text` with `link` is a mention of one of `own` (the reader's addresses):
/// `@…` linked to their address. A mention of someone else is an ordinary link.
pub fn is_mention_of(text: &str, link: &str, own: &[String]) -> bool {
    is_mention_run(text.trim_start(), link) && to_own(link, own)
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
    fn a_mention_in_the_plain_text_is_its_name_then_its_address() {
        // As Outlook writes it: `@Name <mailto:address>`.
        let text = "Salut @Jean Alic, à bientôt";
        let mut st = Styles::plain(text);
        st.restyle(text, 6..16, |s| Style { link: Some(mailto("jean@x.example")), ..s.clone() });
        assert_eq!(to_text(text, &st), "Salut @Jean Alic <mailto:jean@x.example>, à bientôt");
        // Someone known by their address alone: `@address`, then the address again.
        let text = "@jean@x.example";
        let mut st = Styles::plain(text);
        st.restyle(text, 0..15, |s| Style { link: Some(mailto("jean@x.example")), ..s.clone() });
        assert_eq!(to_text(text, &st), "@jean@x.example <mailto:jean@x.example>");
        // Another link is still written out after its text.
        let text = "See the site now";
        let mut st = Styles::plain(text);
        st.restyle(text, 4..12, |s| Style { link: Some("https://x.example".into()), ..s.clone() });
        assert_eq!(to_text(text, &st), "See the site <https://x.example> now");
    }

    /// Whether `id` is a mention's: `OWAAM` and 32 upper-case hexadecimal digits.
    fn outlook_id(id: &str) -> bool {
        id.strip_prefix("OWAAM").is_some_and(|h| h.len() == 32 && h.bytes().all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b)))
    }

    /// The `<a …>` tags of `html`, in order.
    fn anchors(html: &str) -> Vec<&str> {
        html.match_indices("<a ").filter_map(|(at, _)| html.get(at..).and_then(|r| r.get(..r.find('>')? + 1))).collect()
    }

    #[test]
    fn a_mention_goes_out_as_outlook_writes_it() {
        let text = "Salut @Jean Alic et @Zoe Park, puis @Jean Alic, voir le site";
        let mut st = Styles::plain(text);
        let at = |w: &str, nth: usize| {
            let b = text.match_indices(w).nth(nth).map_or(0, |(b, _)| b);
            let from = text.get(..b).map_or(0, |p| p.chars().count());
            from..from + w.chars().count()
        };
        st.restyle(text, at("@Jean Alic", 0), |s| Style { link: Some(mailto("jean@x.example")), ..s.clone() });
        st.restyle(text, at("@Zoe Park", 0), |s| Style { link: Some(mailto("zoe@y.example")), bold: true, ..s.clone() });
        st.restyle(text, at("@Jean Alic", 1), |s| Style { link: Some(mailto("jean@x.example")), font: Some("Calibri".into()), ..s.clone() });
        st.restyle(text, at("site", 0), |s| Style { link: Some("https://x.example".into()), ..s.clone() });
        let mut ids = MentionIds::new([0x1234, 0x5678]);
        let html = crate::rich::to_html_mentioning(text, &st, None, &mut ids);
        // Its id first, then its address, around a span in the message's typeface that isn't
        // underlined.
        let family = "Aptos, Calibri, 'Segoe UI', Arial, sans-serif";
        let tags = anchors(&html);
        assert_eq!(tags.len(), 4, "{html}");
        let mut seen = Vec::new();
        for (tag, addr) in tags.iter().zip(["jean@x.example", "zoe@y.example", "jean@x.example"]) {
            let rest = tag.strip_prefix("<a id=\"").unwrap_or_else(|| panic!("the id comes first: {tag}"));
            let (id, rest) = rest.split_once('"').unwrap_or_default();
            assert!(outlook_id(id), "{id}");
            assert_eq!(rest, format!(" href=\"mailto:{addr}\">"), "{tag}");
            seen.push(id.to_string());
        }
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), 3, "each mention its own id: {html}");
        assert!(html.contains(&format!("\"><span style=\"font-family:{family};text-decoration:none\">@Jean Alic</span></a>")), "{html}");
        assert!(html.contains(&format!("<span style=\"font-family:{family};text-decoration:none\"><b>@Zoe Park</b></span></a>")), "{html}");
        // A run in its own typeface keeps it.
        assert!(html.contains("<span style=\"font-family:'Calibri',sans-serif;text-decoration:none\">@Jean Alic</span></a>"), "{html}");
        // Another link stays an ordinary one, underlined.
        assert!(html.contains("<a href=\"https://x.example\" style=\"text-decoration:underline\">site</a>"), "{html}");
        // Written elsewhere than in a message going out (a copy, a signature), a mention is an
        // ordinary link.
        let copied = crate::rich::to_html(text, &st);
        assert!(!copied.contains("OWAAM") && copied.contains("<a href=\"mailto:jean@x.example\""), "{copied}");
    }

    #[test]
    fn mention_ids_are_drawn_from_the_seed_and_never_twice() {
        let mut ids = MentionIds::new([7, 9]);
        let mut all: Vec<String> = (0..10_000).map(|_| ids.next_id()).collect();
        assert!(all.iter().all(|id| outlook_id(id)), "{:?}", all.first());
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 10_000);
        // Another seed (another message), other ids.
        let (mut a, mut b) = (MentionIds::new([7, 9]), MentionIds::new([8, 9]));
        assert_ne!(a.next_id(), b.next_id());
        assert_ne!(MentionIds::new([1, 2]).next_id(), MentionIds::new([1, 3]).next_id());
    }

    #[test]
    fn a_mention_of_the_reader_is_an_at_linked_to_their_address() {
        let own = vec!["riley@studio.example".to_string()];
        assert!(is_mention_of("@Riley Moreno", "mailto:Riley@Studio.example", &own));
        assert!(is_mention_of(" @Riley", "MAILTO:riley@studio.example?subject=x", &own));
        assert!(!is_mention_of("@Zoe", "mailto:zoe@studio.example", &own), "someone else's");
        assert!(!is_mention_of("riley@studio.example", "mailto:riley@studio.example", &own), "a signature's address");
        assert!(!is_mention_of("@Riley", "https://studio.example", &own));
        assert!(!is_mention_of("@Riley", "mailto:riley@studio.example", &[]));
    }
}
