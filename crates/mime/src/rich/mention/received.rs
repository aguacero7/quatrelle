// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! What is received: whether a message's HTML mentions the account's own address. A mention is
//! a link to one of its addresses whose id is a mention's ([`ID_PREFIX`], as Outlook writes it)
//! or whose text starts with `@`; one in the text the message quotes doesn't count (a reply
//! quoting a message that mentioned the reader, or the reader's own signature, isn't one): what
//! a `<blockquote>` holds, and all that follows where a quoted message starts — Outlook's reply
//! header (`divRplyFwdMsg`, its box with a line along the top), Outlook on the web's separator,
//! Gmail's and Thunderbird's quotes, Quatrelle's own, and the lines its reading of a message's
//! own text stops at ([`own_text`]: an "Original Message" line, a header block, a "wrote:"
//! line…). The HTML is a stranger's: every step is bounded.

use quatrelle_model::lookalike::own_text;

use super::{ID_PREFIX, to_own};

/// Most of the HTML scanned for a mention of the account (a mention sits near the top; the scan
/// is bounded whatever the message's size).
const SCAN_MAX: usize = 512 * 1024;
/// Most `<a` tags looked at.
const ANCHORS_MAX: usize = 10_000;
/// Most attributes read in a tag.
const ATTRS_MAX: usize = 64;

/// The ids of what starts the message quoted under a reply or a forward (lower case): Outlook on
/// the web's separator and Outlook's reply header, Outlook for Mac's quoted part.
const QUOTE_IDS: [&str; 4] = ["appendonsend", "divrplyfwdmsg", "mail-editor-reference-message-container", "olk_src_body_section"];
/// The classes of the same: Gmail's, Thunderbird's, Yahoo's, and Quatrelle's own.
const QUOTE_CLASSES: [&str; 6] = ["gmail_quote", "gmail_attr", "moz-cite-prefix", "moz-forward-container", "yahoo_quoted", crate::QUOTE_CLASS];
/// The tags that start a line of the text read (for [`own_text`]'s lines).
const BLOCKS: [&str; 23] = [
    "p",
    "div",
    "br",
    "tr",
    "li",
    "hr",
    "table",
    "ul",
    "ol",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "blockquote",
    "pre",
    "dt",
    "dd",
    "center",
    "section",
    "header",
    "footer",
];
/// The entities read in the text (the rest are left as written).
const ENTITIES: [(&str, char); 9] = [
    ("&nbsp;", '\u{a0}'),
    ("&#160;", '\u{a0}'),
    ("&#xa0;", '\u{a0}'),
    ("&amp;", '&'),
    ("&lt;", '<'),
    ("&gt;", '>'),
    ("&quot;", '"'),
    ("&#64;", '@'),
    ("&#x40;", '@'),
];

/// Whether the HTML `html` mentions one of `own` (the account's addresses, any case), outside
/// what it quotes. Bounded: the scan stops at [`SCAN_MAX`] bytes and [`ANCHORS_MAX`] links.
pub fn mentions_own(html: &str, own: &[String]) -> bool {
    if own.iter().all(|o| o.trim().is_empty()) {
        return false;
    }
    let mut end = html.len().min(SCAN_MAX);
    while end > 0 && !html.is_char_boundary(end) {
        end -= 1;
    }
    let hay = html.get(..end).unwrap_or_default().to_ascii_lowercase();
    let mut scan = Scan::default();
    scan.run(&hay, own);
    // Those before the first line that starts a quoted message.
    let own_end = own_text(&scan.text).len();
    scan.found.iter().any(|at| *at < own_end)
}

/// The HTML read so far.
#[derive(Default)]
struct Scan {
    /// Its text, a line per block, lower case.
    text: String,
    /// Where each mention of the account found starts in `text`.
    found: Vec<usize>,
    /// The link being read, when it goes to the account.
    link: Option<Link>,
    /// How many `<blockquote>`s are open.
    quoted: usize,
}

/// A link to the account's address being read.
struct Link {
    /// Where it starts in the text.
    at: usize,
    /// Its id is a mention's.
    id: bool,
    /// The first character of its text that isn't a space.
    first: Option<char>,
    /// It's in a `<blockquote>`.
    quoted: bool,
}

impl Scan {
    /// Read `hay` (lower case), up to where a quoted message starts.
    fn run(&mut self, hay: &str, own: &[String]) {
        let mut at = 0;
        let mut anchors = 0usize;
        while at < hay.len() {
            let rest = hay.get(at..).unwrap_or_default();
            let Some(lt) = rest.find('<') else {
                self.words(rest);
                break;
            };
            self.words(rest.get(..lt).unwrap_or_default());
            let start = at + lt;
            let from = hay.get(start..).unwrap_or_default();
            if from.starts_with("<!--") {
                at = from.find("-->").map_or(hay.len(), |e| start + e + 3);
                continue;
            }
            // A `<` that starts no tag (`a < b`) is text.
            if !from.get(1..).and_then(|r| r.chars().next()).is_some_and(|c| c.is_ascii_alphabetic() || c == '/' || c == '!') {
                self.words("<");
                at = start + 1;
                continue;
            }
            // A tag never closed: the rest is no text.
            let Some(len) = tag_len(from) else { break };
            at = start + len;
            let (closing, name, attrs) = parts(from.get(1..len.saturating_sub(1)).unwrap_or_default());
            if !closing && matches!(name, "style" | "script" | "title") {
                let close = format!("</{name}");
                at = hay.get(at..).and_then(|r| r.find(&close)).map_or(hay.len(), |e| at + e);
                continue;
            }
            if !closing && starts_quote(name, attrs) {
                break;
            }
            if BLOCKS.contains(&name) {
                self.line();
            }
            match (name, closing) {
                ("a", false) => {
                    anchors += 1;
                    if anchors > ANCHORS_MAX {
                        break;
                    }
                    self.end_link();
                    let id = attr(attrs, "id").is_some_and(|i| i.starts_with(&ID_PREFIX.to_ascii_lowercase()));
                    self.link = attr(attrs, "href").filter(|h| to_own(h, own)).map(|_| Link {
                        at: self.text.len(),
                        id,
                        first: None,
                        quoted: self.quoted > 0,
                    });
                }
                ("a", true) => self.end_link(),
                ("blockquote", false) => self.quoted = self.quoted.saturating_add(1),
                ("blockquote", true) => self.quoted = self.quoted.saturating_sub(1),
                _ => {}
            }
        }
        self.end_link();
    }

    /// Text between tags: its entities read, its line breaks spaces (as a page shows them).
    fn words(&mut self, raw: &str) {
        if raw.is_empty() {
            return;
        }
        let text = decode(raw);
        if let Some(l) = self.link.as_mut().filter(|l| l.first.is_none()) {
            l.first = text.chars().find(|c| !c.is_whitespace());
        }
        self.text.push_str(&text);
    }

    fn line(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push('\n');
        }
    }

    /// The link read ends: a mention of the account, unless quoted.
    fn end_link(&mut self) {
        if let Some(l) = self.link.take()
            && !l.quoted
            && (l.id || l.first == Some('@'))
        {
            self.found.push(l.at);
        }
    }
}

/// `raw` with the entities of [`ENTITIES`] read, and its line breaks and tabs spaces.
fn decode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let spaced = |out: &mut String, s: &str| out.extend(s.chars().map(|c| if matches!(c, '\n' | '\r' | '\t') { ' ' } else { c }));
    let mut rest = raw;
    while let Some(i) = rest.find('&') {
        spaced(&mut out, rest.get(..i).unwrap_or_default());
        let from = rest.get(i..).unwrap_or_default();
        match ENTITIES.iter().find(|(name, _)| from.starts_with(name)) {
            Some((name, c)) => {
                out.push(*c);
                rest = from.get(name.len()..).unwrap_or_default();
            }
            None => {
                out.push('&');
                rest = from.get(1..).unwrap_or_default();
            }
        }
    }
    spaced(&mut out, rest);
    out
}

/// The length of the tag `s` starts with (`<` to `>`, a `>` in a quoted value left aside), if
/// it's closed.
fn tag_len(s: &str) -> Option<usize> {
    let mut quote: Option<u8> = None;
    let mut after_equals = false;
    for (i, b) in s.bytes().enumerate().skip(1) {
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'>' => return Some(i + 1),
            // A value is quoted only right after its `=` (an apostrophe in a bare one is a letter).
            None if after_equals && (b == b'"' || b == b'\'') => quote = Some(b),
            None => {}
        }
        if quote.is_none() && !b.is_ascii_whitespace() {
            after_equals = b == b'=';
        }
    }
    None
}

/// A tag's inside (between `<` and `>`): whether it closes, its name, its attributes.
fn parts(tag: &str) -> (bool, &str, &str) {
    let (closing, t) = match tag.strip_prefix('/') {
        Some(t) => (true, t),
        None => (false, tag),
    };
    let end = t.find(|c: char| c.is_whitespace() || c == '/').unwrap_or(t.len());
    (closing, t.get(..end).unwrap_or_default(), t.get(end..).unwrap_or_default())
}

/// The value of the attribute `want` in `attrs`, quoted or not; at most [`ATTRS_MAX`] read.
fn attr<'a>(attrs: &'a str, want: &str) -> Option<&'a str> {
    let mut rest = attrs;
    for _ in 0..ATTRS_MAX {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        if rest.is_empty() {
            return None;
        }
        let name_end = rest.find(|c: char| c.is_whitespace() || c == '=' || c == '/').unwrap_or(rest.len());
        let name = rest.get(..name_end)?;
        rest = rest.get(name_end..)?.trim_start();
        let mut value = "";
        if let Some(r) = rest.strip_prefix('=') {
            let r = r.trim_start();
            match r.chars().next() {
                Some(q @ ('"' | '\'')) => {
                    let v = r.get(1..)?;
                    let e = v.find(q).unwrap_or(v.len());
                    value = v.get(..e)?;
                    rest = v.get(e + 1..).unwrap_or_default();
                }
                _ => {
                    let e = r.find(char::is_whitespace).unwrap_or(r.len());
                    value = r.get(..e)?;
                    rest = r.get(e..)?;
                }
            }
        }
        if name == want {
            return Some(value.trim());
        }
    }
    None
}

/// Whether the tag `name` with `attrs` starts a quoted message: its id or class says so, or it's
/// Outlook's header over the message it quotes (a box with a line along its top alone).
fn starts_quote(name: &str, attrs: &str) -> bool {
    if attr(attrs, "id").is_some_and(|id| QUOTE_IDS.contains(&id)) {
        return true;
    }
    if attr(attrs, "class").is_some_and(|c| c.split_whitespace().any(|w| QUOTE_CLASSES.contains(&w))) {
        return true;
    }
    matches!(name, "div" | "p")
        && attr(attrs, "style").is_some_and(|st| {
            let st: String = st.chars().filter(|c| !c.is_whitespace()).collect();
            st.contains("border:none") && st.contains("border-top:")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn me() -> Vec<String> {
        vec!["riley@studio.example".to_string(), "me@big.example".to_string()]
    }

    /// A mention of riley@studio.example exactly as Outlook writes one.
    const OUTLOOK: &str = "<a id=\"OWAAM556BB82FE06D407F83EF8A9FF198E830\" href=\"mailto:riley@studio.example\">\
        <span lang=\"EN-US\" style=\"font-family:&quot;Aptos&quot;,sans-serif;text-decoration:none\">@Riley Moreno</span></a>";

    #[test]
    fn the_html_of_a_received_message_is_scanned_for_a_mention_of_the_account() {
        let own = me();
        assert!(mentions_own(r#"<p>Salut <a href="mailto:riley@studio.example">@Riley</a> !</p>"#, &own));
        // Any case, single quotes, an unquoted href, parameters after the address.
        assert!(mentions_own(r#"<A HREF='MAILTO:Me@Big.Example?subject=hi'>@Me</A>"#, &own));
        assert!(mentions_own(r#"<a href=mailto:riley@studio.example>@Riley</a>"#, &own));
        // A link to someone else, or no link at all, is no mention.
        assert!(!mentions_own(r#"<a href="mailto:zoe@studio.example">@Zoe</a>"#, &own));
        assert!(!mentions_own("<p>@Riley</p>", &own));
        assert!(!mentions_own("<p>hi</p>", &own));
        assert!(!mentions_own("<p>hi</p>", &[]));
    }

    #[test]
    fn a_mention_outlook_wrote_is_recognised() {
        let own = me();
        let html = format!(
            "<html><head><style>p {{margin:0}}</style></head><body><p class=\"MsoNormal\">Bonjour {OUTLOOK}, tu peux regarder ?</p></body></html>"
        );
        assert!(mentions_own(&html, &own), "{html}");
        // Its id is enough, whatever its text.
        let html = "<p><a id=\"OWAAM0123456789ABCDEF0123456789ABCDEF\" href=\"mailto:riley@studio.example\"><span>Riley Moreno</span></a></p>";
        assert!(mentions_own(html, &own));
        // Outlook's mention of someone else is theirs.
        let html = OUTLOOK.replace("riley@studio.example", "zoe@studio.example");
        assert!(!mentions_own(&html, &own));
        // Quatrelle's own, as it goes out.
        let html = "<div><a id=\"OWAAM0123456789ABCDEF0123456789ABCDEF\" href=\"mailto:me@big.example\"><span style=\"font-family:Aptos;text-decoration:none\">@Me</span></a></div>";
        assert!(mentions_own(html, &own));
    }

    #[test]
    fn a_reply_quoting_my_signature_is_no_mention() {
        let own = me();
        // Outlook on the web's reply: the separator, then the quoted message with my signature.
        let html = "<div>Merci, c'est noté.</div><div id=\"appendonsend\"></div><hr style=\"display:inline-block;width:98%\">\
            <div id=\"divRplyFwdMsg\" dir=\"ltr\"><b>De :</b> Riley Moreno &lt;riley@studio.example&gt;<br><b>Envoyé :</b> lundi</div>\
            <div>Bonjour,<br>Riley Moreno<br>Studio<br><a href=\"mailto:riley@studio.example\">riley@studio.example</a></div>";
        assert!(!mentions_own(html, &own), "a quoted signature");
        // My address linked in the author's own text, but not as a mention (no `@`, no id).
        let html = "<p>Write to <a href=\"mailto:riley@studio.example\">riley@studio.example</a>.</p>";
        assert!(!mentions_own(html, &own), "an address isn't a mention");
    }

    #[test]
    fn a_mention_in_the_quoted_text_does_not_count() {
        let own = me();
        let quotes = [
            ("<blockquote type=\"cite\">", "</blockquote>"),
            ("<div id=\"divRplyFwdMsg\"><b>From:</b> Zoe</div><div>", "</div>"),
            ("<div class=\"gmail_quote gmail_quote_container\"><div class=\"gmail_attr\">On Mon, Zoe wrote:</div>", "</div>"),
            ("<div class=\"moz-cite-prefix\">On 3/11/2026, Zoe wrote:</div><div>", "</div>"),
            ("<div style=\"border:none;border-top:solid #E1E1E1 1.0pt;padding:3.0pt 0cm 0cm 0cm\"><p><b>From:</b> Zoe</p></div><div>", "</div>"),
            ("<div class=\"quatrelle-quote\">", "</div>"),
            ("<div>-----Original Message-----</div><div>", "</div>"),
            ("<p><b>De&nbsp;:</b> Zoe Park<br><b>Envoyé&nbsp;:</b> lundi 3 novembre 2026</p><p>", "</p>"),
            ("<p>Le lun. 3 nov. 2026 à 10:00, Zoe Park &lt;zoe@studio.example&gt; a écrit :</p><p>", "</p>"),
        ];
        for (open, close) in quotes {
            let quoted = format!("<div>Voici.</div>{open}Bonjour {OUTLOOK}{close}");
            assert!(!mentions_own(&quoted, &own), "quoted: {quoted}");
            // The same quote under a mention of mine: mine counts.
            let mine = format!("<div>Bonjour {OUTLOOK}</div>{open}Bonjour {OUTLOOK}{close}");
            assert!(mentions_own(&mine, &own), "mine: {mine}");
        }
        // A blockquote closed, the author's text goes on: a mention after it is the author's.
        let after = format!("<blockquote>cité</blockquote><div>Et toi {OUTLOOK} ?</div>");
        assert!(mentions_own(&after, &own), "{after}");
    }

    #[test]
    fn the_scan_is_bounded() {
        let own = me();
        // Many links to others: no mention, and no runaway.
        let mut big = String::from("<p>hi</p>");
        for i in 0..20_000 {
            big.push_str(&format!(r#"<a href="mailto:x{i}@y.example">x</a>"#));
        }
        assert!(!mentions_own(&big, &own));
        // A mention before them is found all the same.
        assert!(mentions_own(&format!("<p>{OUTLOOK}</p>{big}"), &own));
        // Past the first 512 KiB, nothing is read (the cut falling inside a character).
        let far = format!("<p>{}</p>{OUTLOOK}", "é".repeat(SCAN_MAX / 2 + 1));
        assert!(!mentions_own(&far, &own));
        // Broken HTML doesn't throw it.
        for junk in [
            "<a",
            "<a href=\"mailto:riley@studio.example\"",
            "<a href='mailto:riley@studio.example'>@R",
            "<!--",
            "<blockquote",
            "</a></blockquote>@<a >",
        ] {
            let _ = mentions_own(junk, &own);
        }
    }
}
