// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! The session: the client-side fraud watch — bank account numbers in mail, and messages that
//! vanish from the server without the user's hand. Pure checks live in
//! [`lookalike::iban`](quatrelle_model::lookalike::iban); here they run when a message's source
//! arrives, when one is sent, and when a sync removes messages from a folder. Findings are
//! notified once each and written to the account's rule-watch journal; the per-account document
//! is `fraudwatch.json` (salted hashes and last-four only — never an IBAN, never message
//! content, never a secret).

use super::*;
use quatrelle_model::lookalike::iban;
use quatrelle_model::organize::rulewatch as rw;

/// The fraud watch's per-account document.
pub(crate) const FRAUD_DOC: &str = "fraudwatch.json";

/// A message's source this big or less is scanned for IBANs (the same cap as the scam check's).
const SOURCE_MAX: usize = 512 * 1024;

/// The watch's state in memory (the document is loaded on first use, like the rule watch's).
#[derive(Default)]
pub(crate) struct FraudState {
    docs: HashMap<String, iban::FraudDoc>,
    /// What the user removed on this computer, per account and folder: a sync's removals that
    /// are in here are the user's own actions, not vanishings.
    local_removals: HashMap<String, HashMap<String, HashSet<u32>>>,
    /// Finding keys already notified, per account.
    notified: HashMap<String, Vec<String>>,
    /// The recent messages of each Sent Items seen arriving, by number: when they were sent. A
    /// message vanishing from there counts toward a burst only when it is recent.
    recent_sent: HashMap<(String, String), HashMap<u32, i64>>,
    /// Counts the times a document was taken to be changed ([`Session::watch_revision`]).
    revision: u64,
}

/// How many local removals are remembered per account and folder.
const MAX_LOCAL_REMOVALS: usize = 2000;
/// How many notified keys are kept per account.
const MAX_NOTIFIED: usize = 1000;
/// How many recent messages are remembered per Sent Items.
const MAX_RECENT_SENT: usize = 2000;

impl Session {
    /// The account's fraud-watch document, read from `fraudwatch.json` the first time. A document
    /// of another schema, or without a salt, starts over: the hashes are versioned with it.
    pub(crate) fn fraud_doc(&mut self, account: &str) -> &mut iban::FraudDoc {
        self.fraud.revision = self.fraud.revision.wrapping_add(1);
        if !self.fraud.docs.contains_key(account) {
            let doc = match self.store.as_ref().map(|s| s.load_account_doc::<iban::FraudDoc>(account, FRAUD_DOC)) {
                Some(Ok(doc)) if doc.schema == iban::SCHEMA && doc.salt != 0 => doc,
                Some(Ok(_)) => {
                    log::warn!("{account}: the fraud watch's document is of another schema, starting over");
                    iban::FraudDoc::new(0)
                }
                Some(Err(e)) => {
                    log::warn!("{account}: the fraud watch's document couldn't be read, starting empty: {e}");
                    iban::FraudDoc::default()
                }
                None => iban::FraudDoc::default(),
            };
            let doc = if doc.salt == 0 {
                let email = self.account(account).map(|a| a.config.email.clone()).unwrap_or_default();
                iban::FraudDoc::new(iban::hash(0x5eed_5eed, &format!("{account}:{email}")))
            } else {
                doc
            };
            self.fraud.docs.insert(account.to_string(), doc);
        }
        self.fraud.docs.entry(account.to_string()).or_default()
    }

    pub(crate) fn save_fraud(&mut self, account: &str) {
        let Some(store) = &self.store else { return };
        if let Some(doc) = self.fraud.docs.get(account)
            && let Err(e) = store.save_account_doc(account, FRAUD_DOC, doc)
        {
            log::warn!("{account}: the fraud watch's document couldn't be kept: {e}");
        }
    }

    /// A finding is notified once per account, then only written to the journal.
    fn fraud_notice(&mut self, account: &str, f: &iban::FraudFinding) {
        let key = f.key();
        let fresh = {
            let list = self.fraud.notified.entry(account.to_string()).or_default();
            if list.contains(&key) {
                false
            } else {
                list.push(key);
                if list.len() > MAX_NOTIFIED {
                    let drop = list.len() - MAX_NOTIFIED;
                    list.drain(..drop);
                }
                true
            }
        };
        if !fresh {
            return;
        }
        match f {
            iban::FraudFinding::NewBankDetails { who, last4, asked: true } => self.notice_with(
                "A message from {who} asks for a change of bank details (new account ending {last4}) — confirm by phone, at a number you already know, before paying",
                &[("who", who.as_str()), ("last4", last4.as_str())],
                true,
            ),
            iban::FraudFinding::NewBankDetails { who, last4, .. } => self.notice_with(
                "A message from {who} carries a new bank account number (ending {last4}) — confirm by phone before paying",
                &[("who", who.as_str()), ("last4", last4.as_str())],
                true,
            ),
            iban::FraudFinding::UnknownOutgoing { last4 } => self.notice_with(
                "This message carries a bank account number you've never sent before (ending {last4}) — confirm by phone before paying",
                &[("last4", last4.as_str())],
                true,
            ),
            iban::FraudFinding::Vanished { folder, count } => self.notice_with(
                "{count} message(s) disappeared from {folder} without you deleting them — the mailbox may be compromised",
                &[("folder", folder.as_str()), ("count", &count.to_string())],
                true,
            ),
            iban::FraudFinding::VanishedBurst { folder, count } => self.notice_with(
                "{count} messages disappeared from {folder} in the last hour — the mailbox may be compromised",
                &[("folder", folder.as_str()), ("count", &count.to_string())],
                true,
            ),
        }
    }

    /// A finding goes to the account's journal too (the rule watch's), so the audit page shows
    /// everything in one place. No message content, no IBAN: the finding's key and kind only.
    fn fraud_journal(&mut self, account: &str, f: &iban::FraudFinding) {
        let entry = rw::JournalEntry {
            at: self.clock.now,
            rule_id: String::new(),
            rule_name: match f {
                iban::FraudFinding::NewBankDetails { .. } => "iban".to_string(),
                iban::FraudFinding::UnknownOutgoing { .. } => "iban-out".to_string(),
                _ => "vanished".to_string(),
            },
            change: rw::Change::Added,
            severity: f.severity(),
            reasons: vec![rw::Reason::Other(f.key())],
            coverage: rw::Coverage::Complete,
            signal: None,
            signal_reason: None,
        };
        let journal = self.watch_journal(account);
        journal.entries.push(entry);
        if journal.entries.len() > rw::MAX_JOURNAL_ENTRIES {
            let drop = journal.entries.len() - rw::MAX_JOURNAL_ENTRIES;
            journal.entries.drain(..drop);
        }
    }

    fn fraud_found(&mut self, account: &str, findings: Vec<iban::FraudFinding>) {
        for f in &findings {
            if f.severity() >= rw::Severity::Warning {
                self.fraud_notice(account, f);
            }
            self.fraud_journal(account, f);
        }
        if !findings.is_empty() {
            self.save_fraud(account);
            log::info!("{account}: fraud watch: {} finding(s)", findings.len());
        }
    }

    /// A message's source arrived: scan its text (plain and HTML-as-text) for bank account
    /// numbers under its sender.
    pub(crate) fn iban_body(&mut self, key: &MessageKey, raw: &[u8]) {
        if !self.prefs.watch_fraud {
            return;
        }
        if raw.len() > SOURCE_MAX {
            return;
        }
        // The user's own mail (sent, drafted) carries the numbers they give out, not a
        // correspondent's.
        if self.folder(&key.account, &key.folder).is_some_and(|f| matches!(f.role, FolderRole::Sent | FolderRole::Drafts)) || key.folder == OUTBOX {
            return;
        }
        let Some(parsed) = quatrelle_mime::parse(raw) else { return };
        let from = parsed.from.email.trim().to_string();
        if from.is_empty() || self.own_addresses().iter().any(|a| a.email.trim().eq_ignore_ascii_case(&from)) {
            return;
        }
        let mut text = parsed.text.clone();
        if let Some(html) = quatrelle_mime::html_body(raw) {
            text.push('\n');
            text.push_str(&quatrelle_mime::html_to_text(&html));
        }
        let account = key.account.clone();
        let now = self.clock.now;
        let (findings, recorded) = {
            let doc = self.fraud_doc(&account);
            iban::audit_incoming(doc, now, &from, &text)
        };
        // A baseline recorded is kept at once: a restart mustn't make the next number the first.
        if recorded && findings.is_empty() {
            self.save_fraud(&account);
        }
        self.fraud_found(&account, findings);
    }

    /// A message is going out: a bank account number never seen in sent mail is warned about
    /// (the message still goes out — the user confirms by phone).
    pub(crate) fn iban_outgoing(&mut self, account: &str, body: &str, html: &str) {
        if !self.prefs.watch_fraud {
            return;
        }
        let mut text = body.to_string();
        if !html.is_empty() {
            text.push('\n');
            text.push_str(&quatrelle_mime::html_to_text(html));
        }
        let findings = {
            let doc = self.fraud_doc(account);
            iban::audit_outgoing(doc, &text)
        };
        self.fraud_found(account, findings);
    }

    /// The user moved or deleted `uid` out of `folder` on this computer: remembered, so a sync
    /// that reports it gone isn't read as a vanishing.
    pub(crate) fn note_local_removal(&mut self, account: &str, folder: &str, uid: u32) {
        let folders = self.fraud.local_removals.entry(account.to_string()).or_default();
        let set = folders.entry(folder.to_string()).or_default();
        if set.len() >= MAX_LOCAL_REMOVALS {
            set.clear();
        }
        set.insert(uid);
    }

    /// A sync brought `upserts` into Sent Items: the recent ones are remembered, with when they
    /// were sent, so that their vanishing can be told from old mail taken away.
    pub(crate) fn note_sent_arrivals(&mut self, account: &str, folder: &str, upserts: &[Arc<Summary>]) {
        let since = self.clock.now.saturating_sub(iban::RECENT_SECS);
        let recent = self.fraud.recent_sent.entry((account.to_string(), folder.to_string())).or_default();
        recent.retain(|_, date| *date >= since);
        for m in upserts.iter().filter(|m| m.date >= since) {
            if recent.len() >= MAX_RECENT_SENT {
                break;
            }
            recent.insert(m.key.uid, m.date);
        }
    }

    /// A sync removed `removed` from `folder`: those not removed locally vanished, and those sent
    /// recently (known from the folder in memory, or seen arriving) count toward a burst.
    pub(crate) fn iban_vanished(&mut self, account: &str, folder: &str, is_sent_items: bool, removed: &HashSet<u32>) {
        if !self.prefs.watch_fraud || removed.is_empty() {
            return;
        }
        let gone: Vec<u32> = {
            let local = self.fraud.local_removals.entry(account.to_string()).or_default().entry(folder.to_string()).or_default();
            let gone = removed.iter().copied().filter(|uid| !local.contains(uid)).collect();
            local.retain(|uid| !removed.contains(uid));
            gone
        };
        if gone.is_empty() {
            return;
        }
        let since = self.clock.now.saturating_sub(iban::RECENT_SECS);
        let mut recent = 0usize;
        if is_sent_items {
            let k = (account.to_string(), folder.to_string());
            let wanted: HashSet<u32> = gone.iter().copied().collect();
            let held: HashMap<u32, i64> = self
                .cache
                .get(&k)
                .map(|st| st.messages.iter().filter(|m| wanted.contains(&m.key.uid)).map(|m| (m.key.uid, m.date)).collect())
                .unwrap_or_default();
            let seen = self.fraud.recent_sent.entry(k).or_default();
            for uid in &gone {
                if held.get(uid).or_else(|| seen.get(uid)).is_some_and(|date| *date >= since) {
                    recent += 1;
                }
                seen.remove(uid);
            }
        }
        let now = self.clock.now;
        let findings = {
            let doc = self.fraud_doc(account);
            iban::audit_vanished(doc, now, folder, is_sent_items, gone.len(), recent)
        };
        self.fraud_found(account, findings);
    }

    /// `security.watch.fraud`: turn the fraud watch (bank account numbers, vanished messages)
    /// on or off (on by default).
    pub fn set_watch_fraud(&mut self, on: Option<bool>) -> CmdResult {
        if let Some(on) = on {
            self.prefs.watch_fraud = on;
        }
        Ok(serde_json::json!({ "watchFraud": self.prefs.watch_fraud }))
    }

    /// The whole security watch for the interface, read-only: the rules and signals' snapshot
    /// plus the journal and the fraud watch's findings.
    pub fn security_snapshot(&self, account: &str) -> serde_json::Value {
        let mut v = self.watch_snapshot(account);
        if let Some(o) = v.as_object_mut() {
            o.insert("journal".to_string(), self.watch_journal_snapshot(account));
            o.insert("fraud".to_string(), self.fraud_snapshot(account));
        }
        v
    }

    /// How many times a fraud document was taken to be changed ([`Session::watch_revision`]).
    pub(crate) fn fraud_revision(&self) -> u64 {
        self.fraud.revision
    }

    /// The fraud watch's part of the security report (read-only; the UI's banner and audit page
    /// read this).
    pub fn fraud_snapshot(&self, account: &str) -> serde_json::Value {
        match self.fraud.docs.get(account) {
            Some(doc) => {
                let findings: Vec<serde_json::Value> = doc
                    .findings
                    .iter()
                    .map(|f| {
                        let mut v = serde_json::to_value(f).unwrap_or(serde_json::Value::Null);
                        if let Some(o) = v.as_object_mut() {
                            o.insert("severity".to_string(), serde_json::to_value(f.severity()).unwrap_or(serde_json::Value::Null));
                        }
                        v
                    })
                    .collect();
                serde_json::json!({
                    "schema": doc.schema,
                    "correspondents": doc.correspondents.len(),
                    "findings": findings,
                    "vanished": doc.vanished,
                })
            }
            None => serde_json::json!({ "schema": 0, "correspondents": 0, "findings": [], "vanished": [] }),
        }
    }
}
