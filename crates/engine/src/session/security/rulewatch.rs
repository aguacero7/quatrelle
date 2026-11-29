// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! The session: the rule watch — auditing the mail rules the account's server keeps, for signs
//! of a compromised mailbox (a rule that forwards outside and deletes, made over the web).
//!
//! The network layer reads every rule the server lists into [`rulewatch::Rule`]s and sends them
//! with `Event::ServerRules`; here each read is audited against the baseline the user accepted
//! (`security.rules.accept` is the only thing that moves it), the findings go to the account's
//! journal, and a `Warning` or `Critical` one is notified once. The per-account documents are
//! `rulewatch.json` (baseline, state, last list, findings, what was notified) and
//! `rulewatch-journal.json`; no message content, no secret ever lands in them. A read that fails
//! (EWS disabled, server down) sets the state to Unavailable and changes nothing else: an error
//! is never read as « no rules ».

use super::*;
use quatrelle_model::organize::rulewatch as rw;

/// The watch's per-account state in memory (the documents are loaded on first use, like the
/// scam check's).
#[derive(Default)]
pub(crate) struct WatchState {
    docs: HashMap<String, rw::WatchDoc>,
    journals: HashMap<String, rw::Journal>,
    /// When each account's next scheduled read is due (unix seconds); an account not yet in it
    /// is due now.
    due: HashMap<String, i64>,
}

/// How many trusted domains one account may list.
const MAX_TRUSTED_DOMAINS: usize = 50;

impl Session {
    /// The account's rule-watch document, read from `rulewatch.json` the first time.
    pub(crate) fn watch_doc(&mut self, account: &str) -> &mut rw::WatchDoc {
        if !self.watch.docs.contains_key(account) {
            let doc = match self.store.as_ref().map(|s| s.load_account_doc::<rw::WatchDoc>(account, rw::WATCH_DOC)) {
                Some(Ok(doc)) => doc,
                Some(Err(e)) => {
                    log::warn!("{account}: the rule watch's document couldn't be read, starting empty: {e}");
                    rw::WatchDoc::default()
                }
                None => rw::WatchDoc::default(),
            };
            self.watch.docs.insert(account.to_string(), doc);
        }
        self.watch.docs.entry(account.to_string()).or_default()
    }

    /// The account's audit journal, read from `rulewatch-journal.json` the first time.
    fn watch_journal(&mut self, account: &str) -> &mut rw::Journal {
        if !self.watch.journals.contains_key(account) {
            let journal = match self.store.as_ref().map(|s| s.load_account_doc::<rw::Journal>(account, rw::WATCH_JOURNAL)) {
                Some(Ok(j)) => j,
                Some(Err(e)) => {
                    log::warn!("{account}: the rule watch's journal couldn't be read, starting empty: {e}");
                    rw::Journal::default()
                }
                None => rw::Journal::default(),
            };
            self.watch.journals.insert(account.to_string(), journal);
        }
        self.watch.journals.entry(account.to_string()).or_default()
    }

    fn save_watch(&mut self, account: &str) {
        let Some(store) = &self.store else { return };
        if let Some(doc) = self.watch.docs.get(account)
            && let Err(e) = store.save_account_doc(account, rw::WATCH_DOC, doc)
        {
            log::warn!("{account}: the rule watch's document couldn't be kept: {e}");
        }
        if let Some(journal) = self.watch.journals.get(account)
            && let Err(e) = store.save_account_doc(account, rw::WATCH_JOURNAL, journal)
        {
            log::warn!("{account}: the rule watch's journal couldn't be kept: {e}");
        }
    }

    /// Queue the watch's read of one account's rules (`Job::AuditRules`: every answer is an
    /// event, a failure included).
    pub(crate) fn queue_rule_audit(&mut self, account: &str) {
        let ours: Vec<String> = self.rules.iter().filter(|r| r.account.as_deref() == Some(account)).filter_map(|r| r.remote_id.clone()).collect();
        self.jobs.push(quatrelle_model::Job::AuditRules { account: account.to_string(), ours, categories: self.rule_keywords() });
    }

    /// The watch's periodic pass: every account whose read is due is asked again. Called from
    /// `Session::tick`.
    pub(crate) fn watch_tick(&mut self) {
        let now = self.clock.now;
        let mut due: Vec<String> = Vec::new();
        for a in self.accounts.iter().map(|a| a.config.id.clone()) {
            // Only a connected account is read (at the connection, after the sync): one that
            // never signed in has no server to ask.
            let connected = self.account(&a).is_some_and(|x| matches!(x.status, SyncStatus::Online { .. } | SyncStatus::Syncing { .. }));
            if !connected {
                continue;
            }
            match self.watch.due.get(&a) {
                Some(&t) if t > now => {}
                _ => due.push(a),
            }
        }
        for a in due {
            self.queue_rule_audit(&a);
            let interval = self.watch_doc(&a).interval_secs.max(60) as i64;
            self.watch.due.insert(a, now + interval);
        }
    }

    /// Audit one account's rules from a `ServerRules` event: `watch` is every rule the server
    /// listed; `error` means the read failed.
    pub(crate) fn rulewatch_audit(&mut self, account: &str, watch: Vec<rw::Rule>, error: Option<String>) {
        let now = self.clock.now;
        let trusted = self.watch_doc(account).trusted_domains.clone();
        let own: Vec<String> = match self.account(account) {
            Some(a) => rw::own_domains(&a.config.email, &a.config.username, &trusted),
            None => trusted,
        };
        let (findings, coverage) = match &error {
            Some(e) => {
                // Unavailable — never « no rules », and the baseline is left alone.
                let doc = self.watch_doc(account);
                doc.state = rw::WatchState::Unavailable;
                doc.last_error = Some(e.clone());
                doc.last_audit = now;
                (Vec::new(), rw::coverage(&watch))
            }
            None => {
                let doc = self.watch_doc(account);
                doc.last_rules = watch.clone();
                doc.last_audit = now;
                doc.last_error = None;
                let cov = rw::coverage(&watch);
                doc.state = match cov {
                    rw::Coverage::Complete => rw::WatchState::Complete,
                    rw::Coverage::Partial => rw::WatchState::Partial,
                };
                let baseline = doc.baseline.clone();
                let findings = rw::audit(&own, baseline.as_deref(), &watch);
                doc.findings = findings.clone();
                (findings, cov)
            }
        };
        for f in &findings {
            let journal = self.watch_journal(account);
            journal.entries.push(rw::JournalEntry {
                at: now,
                rule_id: f.rule_id.clone(),
                rule_name: f.rule_name.clone(),
                change: f.change,
                severity: f.severity,
                reasons: f.reasons.clone(),
                coverage,
            });
            if journal.entries.len() > rw::MAX_JOURNAL_ENTRIES {
                let drop = journal.entries.len() - rw::MAX_JOURNAL_ENTRIES;
                journal.entries.drain(..drop);
            }
            if f.severity >= rw::Severity::Warning {
                let key = f.key();
                let fresh = {
                    let doc = self.watch_doc(account);
                    if doc.notified.contains(&key) {
                        false
                    } else {
                        doc.notified.push(key);
                        if doc.notified.len() > rw::MAX_NOTIFIED {
                            let drop = doc.notified.len() - rw::MAX_NOTIFIED;
                            doc.notified.drain(..drop);
                        }
                        true
                    }
                };
                if fresh {
                    match f.severity {
                        rw::Severity::Critical => self.notice_with(
                            "A rule on this account looks like an intruder's — it forwards mail outside or deletes it: {rule}",
                            &[("rule", f.rule_name.as_str())],
                            true,
                        ),
                        _ => self.notice_with("A rule on this account looks suspicious: {rule}", &[("rule", f.rule_name.as_str())], true),
                    }
                }
            }
        }
        self.save_watch(account);
        log::info!("{account}: rule watch: {} findings, state {:?}", findings.len(), self.watch.docs.get(account).map(|d| d.state));
    }

    /// `security.rules.accept`: the rules as last read become the baseline (« this is me »).
    pub(crate) fn watch_accept(&mut self, account: &str) -> CmdResult {
        let (last, trusted) = {
            let doc = self.watch_doc(account);
            (doc.last_rules.clone(), doc.trusted_domains.clone())
        };
        let own: Vec<String> = match self.account(account) {
            Some(a) => rw::own_domains(&a.config.email, &a.config.username, &trusted),
            None => trusted,
        };
        let n_findings = {
            let doc = self.watch_doc(account);
            doc.baseline = Some(last.clone());
            doc.findings = rw::audit(&own, Some(&last), &last);
            doc.findings.len()
        };
        self.save_watch(account);
        Ok(serde_json::json!({ "account": account, "accepted": last.len(), "findings": n_findings }))
    }

    /// `security.rules.trustedDomains`: the account's extra trusted domains (stored in its
    /// rule-watch document).
    pub(crate) fn watch_set_trusted(&mut self, account: &str, domains: Vec<String>) -> CmdResult {
        let mut kept: Vec<String> = Vec::new();
        for d in domains {
            if kept.len() >= MAX_TRUSTED_DOMAINS {
                break;
            }
            if let Some(d) = rw::domain_of(&format!("x@{d}"))
                && !kept.contains(&d)
            {
                kept.push(d);
            }
        }
        let n = kept.len();
        self.watch_doc(account).trusted_domains = kept;
        self.save_watch(account);
        Ok(serde_json::json!({ "account": account, "trustedDomains": n }))
    }

    /// `security.rules.audit`'s answer: the state and findings of the last audit, and a fresh
    /// read queued.
    pub(crate) fn watch_report(&mut self, account: &str) -> CmdResult {
        self.queue_rule_audit(account);
        let doc = self.watch_doc(account);
        Ok(serde_json::json!({
            "account": account,
            "state": serde_json::to_value(doc.state).unwrap_or_default(),
            "lastError": doc.last_error,
            "lastAudit": doc.last_audit,
            "intervalSecs": doc.interval_secs,
            "trustedDomains": doc.trusted_domains,
            "rules": doc.last_rules.len(),
            "findings": doc.findings,
        }))
    }
}
