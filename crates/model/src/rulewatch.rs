// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Watching the mail rules a server keeps, for signs of a compromised mailbox.
//!
//! Pure, no I/O: the fetchers in `net` (EWS, Graph, Sieve) turn each rule the server lists
//! into a [`Rule`] — every rule, including the ones Quatrelle made itself and ones with no
//! name, since an attacker's rule must not hide among them — and the engine runs [`audit`]
//! over the list against the baseline the user accepted. Nothing here reads a message's
//! content, and no secret ever lands in a persisted document (see [`WatchDoc`]).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A rule as the server keeps it, reduced to what an audit needs. `unsupported` is the
/// server's own word for a rule it runs but won't describe (or that is in error): kept, and
/// it makes the watch partial.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    #[serde(default)]
    pub unsupported: bool,
    #[serde(default)]
    pub conditions: Vec<Condition>,
    #[serde(default)]
    pub actions: Vec<Action>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Condition {
    SubjectContains(Vec<String>),
    BodyContains(Vec<String>),
    FromContains(Vec<String>),
    Other(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    /// `ForwardToRecipients` / `ForwardAsAttachmentToRecipients` (EWS), `forwardTo` (Graph).
    Forward(Vec<String>),
    /// `RedirectToRecipients` (EWS), `redirect` (Sieve), `redirectTo` (Graph).
    Redirect(Vec<String>),
    Delete,
    PermanentDelete,
    MoveTo(String),
    MarkRead,
    StopProcessing,
    /// Anything the parser doesn't know: never taken as harmless, it makes the watch partial.
    Other(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Severity {
    #[default]
    Info,
    Warning,
    Critical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Change {
    /// First audit ever: no baseline, the rule was already there.
    Existing,
    Added,
    Modified,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    ExternalForward { targets: Vec<String> },
    Deletes,
    MovedToLowTrafficFolder { folder: String },
    SilentMove,
    MatchesEverything,
    SensitiveKeywords { keywords: Vec<String> },
    SuspiciousName,
}

/// One rule worth telling the user about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub rule_id: String,
    pub rule_name: String,
    pub change: Change,
    pub severity: Severity,
    pub reasons: Vec<Reason>,
}

impl Finding {
    /// A stable fingerprint, so a finding still there at the next audit is notified only once.
    pub fn key(&self) -> String {
        format!("{}|{:?}|{:?}", self.rule_id, self.change, self.reasons)
    }
}

/// Whether the watch could see everything the server runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Coverage {
    #[default]
    Complete,
    /// Some rule (or action) the parser couldn't read: the server may be running more than
    /// what was seen — shown as partial, never as "all is well".
    Partial,
}

/// The watch's verdict on a list of rules: partial as soon as one rule is unsupported or has
/// an action the parser didn't know.
pub fn coverage(rules: &[Rule]) -> Coverage {
    let partial = rules.iter().any(|r| r.unsupported || r.actions.iter().any(|a| matches!(a, Action::Other(_))));
    if partial { Coverage::Partial } else { Coverage::Complete }
}

/// The account's own domains: its address's and its login's (when that is an address), plus
/// the ones the user added as trusted.
pub fn own_domains(email: &str, username: &str, trusted: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for a in [email, username] {
        if let Some(d) = domain_of(a)
            && !out.contains(&d)
        {
            out.push(d);
        }
    }
    for d in trusted {
        let d = d.trim().trim_start_matches('@').trim_end_matches('.').to_lowercase();
        if !d.is_empty() && !out.contains(&d) {
            out.push(d);
        }
    }
    out
}

/// The state of the watch on one account, as kept in its document.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WatchState {
    #[default]
    NeverRun,
    Complete,
    Partial,
    /// The server's rules couldn't be read (EWS disabled, server down…): never read as "no
    /// rules", and the baseline is left alone.
    Unavailable,
}

/// The per-account document `rulewatch.json`: the baseline the user accepted, the last list
/// the server gave, the findings of the last audit and what was already notified. No message
/// content, no secret.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchDoc {
    #[serde(default = "watch_schema")]
    pub schema_version: u32,
    /// The rules accepted as they are (« this is me »): the audit compares the server's list
    /// to this one. Advanced only by `security.rules.accept`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline: Option<Vec<Rule>>,
    /// The last list the server gave.
    #[serde(default)]
    pub last_rules: Vec<Rule>,
    #[serde(default)]
    pub state: WatchState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    /// When the last audit ran, in seconds since the epoch.
    #[serde(default)]
    pub last_audit: i64,
    /// How often the watch reads the rules again, in seconds.
    #[serde(default = "default_interval")]
    pub interval_secs: u64,
    /// Extra domains of the organisation, added by `security.rules.trustedDomains`.
    #[serde(default)]
    pub trusted_domains: Vec<String>,
    /// Fingerprints of the findings already notified.
    #[serde(default)]
    pub notified: Vec<String>,
    /// The findings of the last audit.
    #[serde(default)]
    pub findings: Vec<Finding>,
}

impl Default for WatchDoc {
    fn default() -> Self {
        // The same defaults an empty document reads with.
        Self {
            schema_version: WATCH_SCHEMA,
            baseline: None,
            last_rules: Vec::new(),
            state: WatchState::NeverRun,
            last_error: None,
            last_audit: 0,
            interval_secs: DEFAULT_INTERVAL_SECS,
            trusted_domains: Vec::new(),
            notified: Vec::new(),
            findings: Vec::new(),
        }
    }
}

/// One line of the per-account audit journal `rulewatch-journal.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalEntry {
    /// When, in seconds since the epoch.
    pub at: i64,
    pub rule_id: String,
    pub rule_name: String,
    pub change: Change,
    pub severity: Severity,
    #[serde(default)]
    pub reasons: Vec<Reason>,
    pub coverage: Coverage,
}

/// The per-account audit journal.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Journal {
    #[serde(default = "watch_schema")]
    pub schema_version: u32,
    #[serde(default)]
    pub entries: Vec<JournalEntry>,
}

impl Default for Journal {
    fn default() -> Self {
        Self { schema_version: WATCH_SCHEMA, entries: Vec::new() }
    }
}

pub const WATCH_DOC: &str = "rulewatch.json";
pub const WATCH_JOURNAL: &str = "rulewatch-journal.json";
pub const WATCH_SCHEMA: u32 = 1;
/// The journal is capped: a hostile server listing thousands of rules must not grow it forever.
pub const MAX_JOURNAL_ENTRIES: usize = 500;
pub const MAX_NOTIFIED: usize = 1000;
pub const DEFAULT_INTERVAL_SECS: u64 = 600;

fn watch_schema() -> u32 {
    WATCH_SCHEMA
}

fn default_interval() -> u64 {
    DEFAULT_INTERVAL_SECS
}

/// A rule as a foreign rule holds it (Graph, Sieve): when the server rule is fully known
/// (`runnable`), its conditions and actions are mapped; anything else becomes `Other` — so a
/// source whose parser is lossy reports a partial watch rather than missing a rule.
pub fn from_foreign(f: &crate::organize::ForeignRule) -> Rule {
    use crate::organize::{Condition as C, RuleAction as A};
    let (conditions, actions) = match &f.rule {
        Some(r) => {
            let conditions = r
                .conditions
                .iter()
                .map(|c| match c {
                    C::From(t) => Condition::FromContains(vec![t.clone()]),
                    C::FromAny(t) => Condition::FromContains(t.clone()),
                    C::Subject(t) => Condition::SubjectContains(vec![t.clone()]),
                    C::SubjectAny(t) => Condition::SubjectContains(t.clone()),
                    C::AnyText(t) => Condition::BodyContains(vec![t.clone()]),
                    other => Condition::Other(format!("{other:?}")),
                })
                .collect();
            let actions = r
                .actions
                .iter()
                .map(|a| match a {
                    A::MoveTo(path) => Action::MoveTo(path.clone()),
                    A::MoveToRole(role) => Action::MoveTo(role.code().to_string()),
                    A::MarkRead => Action::MarkRead,
                    A::Delete => Action::Delete,
                    other => Action::Other(format!("{other:?}")),
                })
                .collect();
            (conditions, actions)
        }
        None => (Vec::new(), vec![Action::Other("the server wouldn't say what it does".into())]),
    };
    Rule { id: f.id.clone(), name: f.name.clone(), enabled: f.enabled, unsupported: !f.runnable && f.rule.is_none(), conditions, actions }
}

const SENSITIVE_KEYWORDS: &[&str] =
    &["invoice", "facture", "payment", "paiement", "virement", "iban", "wire", "password", "mot de passe", "security", "sécurité", "bank", "banque"];

/// Folders where a message leaves the user's sight.
const DISPOSAL_FOLDERS: &[&str] = &["deleted", "éléments supprimés", "trash", "corbeille", "junk", "courrier indésirable", "spam"];

/// Folders one almost never looks at.
const LOW_TRAFFIC_FOLDERS: &[&str] = &["rss", "archive", "conversation history", "historique des conversations"];

/// The domain of an address, lowercased, `Name <a@b.c>` included; `None` when it isn't one.
pub fn domain_of(addr: &str) -> Option<String> {
    let inner = addr.rsplit('<').next().unwrap_or(addr);
    let inner = inner.trim_end_matches('>').trim();
    let (_, domain) = inner.rsplit_once('@')?;
    let domain = domain.trim().trim_end_matches('.').to_lowercase();
    if domain.is_empty() || domain.contains(char::is_whitespace) { None } else { Some(domain) }
}

fn is_internal(addr: &str, own_domains: &[String]) -> bool {
    let Some(domain) = domain_of(addr) else {
        return false; // an unreadable address is treated as external
    };
    own_domains.iter().any(|own| {
        let own = own.trim().trim_start_matches('@').to_lowercase();
        !own.is_empty() && (domain == own || domain.ends_with(&format!(".{own}")))
    })
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack.contains(n))
}

fn suspicious_name(name: &str) -> bool {
    let name = name.trim();
    name.chars().count() <= 1 || name.chars().all(|c| !c.is_alphanumeric())
}

fn severity_of(reason: &Reason) -> Severity {
    match reason {
        Reason::ExternalForward { .. } | Reason::Deletes => Severity::Critical,
        Reason::MovedToLowTrafficFolder { .. }
        | Reason::SilentMove
        | Reason::MatchesEverything
        | Reason::SensitiveKeywords { .. }
        | Reason::SuspiciousName => Severity::Warning,
    }
}

fn analyse(rule: &Rule, own_domains: &[String]) -> Vec<Reason> {
    let mut external: Vec<String> = Vec::new();
    let mut deletes = false;
    let mut mark_read = false;
    let mut moved = false;
    let mut low_traffic: Option<String> = None;

    for action in &rule.actions {
        match action {
            Action::Forward(targets) | Action::Redirect(targets) => {
                for target in targets {
                    if !is_internal(target, own_domains) {
                        external.push(target.clone());
                    }
                }
            }
            Action::Delete | Action::PermanentDelete => deletes = true,
            Action::MoveTo(folder) => {
                moved = true;
                let f = folder.to_lowercase();
                if contains_any(&f, DISPOSAL_FOLDERS) {
                    deletes = true;
                } else if contains_any(&f, LOW_TRAFFIC_FOLDERS) {
                    low_traffic = Some(folder.clone());
                }
            }
            Action::MarkRead => mark_read = true,
            Action::StopProcessing | Action::Other(_) => {}
        }
    }

    let mut keywords: Vec<String> = Vec::new();
    for cond in &rule.conditions {
        let terms = match cond {
            Condition::SubjectContains(t) | Condition::BodyContains(t) | Condition::FromContains(t) => t,
            Condition::Other(_) => continue,
        };
        for term in terms {
            let term = term.to_lowercase();
            for kw in SENSITIVE_KEYWORDS {
                if term.contains(kw) && !keywords.iter().any(|k| k == kw) {
                    keywords.push((*kw).to_string());
                }
            }
        }
    }
    keywords.sort();

    let mut reasons = Vec::new();
    if !external.is_empty() {
        reasons.push(Reason::ExternalForward { targets: external });
    }
    if deletes {
        reasons.push(Reason::Deletes);
    }
    if let Some(folder) = low_traffic {
        reasons.push(Reason::MovedToLowTrafficFolder { folder });
    }
    if mark_read && (moved || deletes) {
        reasons.push(Reason::SilentMove);
    }
    if rule.conditions.is_empty() && !rule.actions.is_empty() {
        reasons.push(Reason::MatchesEverything);
    }
    if !keywords.is_empty() {
        reasons.push(Reason::SensitiveKeywords { keywords });
    }
    if suspicious_name(&rule.name) {
        reasons.push(Reason::SuspiciousName);
    }
    reasons
}

/// Compares the current list to the baseline (`None` at the very first audit) and returns the
/// rules worth reporting, most severe first.
///
/// Only enabled rules are examined. A rule the baseline doesn't hold is `Added`, one that
/// changed is `Modified`, one there at the first audit is `Existing`; a rule that disappeared
/// is not reported, and a rule turned off is not reported either (a reactivated one is
/// `Modified`, since the baseline holds it disabled). The audit never looks at whether
/// Quatrelle could run the rule itself: an unknown action is `Other`, never harmless.
pub fn audit(own_domains: &[String], previous: Option<&[Rule]>, current: &[Rule]) -> Vec<Finding> {
    let old: HashMap<&str, &Rule> = previous.unwrap_or(&[]).iter().map(|r| (r.id.as_str(), r)).collect();

    let mut findings = Vec::new();
    for rule in current {
        if !rule.enabled {
            continue;
        }
        let change = match (previous, old.get(rule.id.as_str())) {
            (None, _) => Change::Existing,
            (Some(_), None) => Change::Added,
            (Some(_), Some(prev)) if **prev == *rule => continue,
            (Some(_), Some(_)) => Change::Modified,
        };

        let reasons = analyse(rule, own_domains);
        if reasons.is_empty() {
            continue;
        }

        let mut severity = reasons.iter().map(severity_of).max().unwrap_or(Severity::Info);
        // Sensitive keywords on top of a risky action: one step up.
        let has_keywords = reasons.iter().any(|r| matches!(r, Reason::SensitiveKeywords { .. }));
        let has_risky_action =
            reasons.iter().any(|r| matches!(r, Reason::ExternalForward { .. } | Reason::Deletes | Reason::MovedToLowTrafficFolder { .. }));
        if has_keywords && has_risky_action {
            severity = Severity::Critical;
        }

        findings.push(Finding { rule_id: rule.id.clone(), rule_name: rule.name.clone(), change, severity, reasons });
    }

    findings.sort_by(|a, b| b.severity.cmp(&a.severity).then_with(|| a.rule_id.cmp(&b.rule_id)));
    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own() -> Vec<String> {
        vec!["example.org".to_string()]
    }

    fn rule(id: &str, name: &str, conditions: Vec<Condition>, actions: Vec<Action>) -> Rule {
        Rule { id: id.to_string(), name: name.to_string(), enabled: true, unsupported: false, conditions, actions }
    }

    fn cond() -> Vec<Condition> {
        vec![Condition::FromContains(vec!["newsletter".to_string()])]
    }

    #[test]
    fn domain_parsing() {
        assert_eq!(domain_of("Bob <bob@Evil.EXAMPLE>").as_deref(), Some("evil.example"));
        assert_eq!(domain_of("a@Sub.Example.ORG.").as_deref(), Some("sub.example.org"));
        assert_eq!(domain_of("pas-une-adresse"), None);
        assert_eq!(domain_of("a@"), None);
        assert_eq!(domain_of("a@ex ample.org"), None);
    }

    #[test]
    fn own_domains_come_from_the_addresses_and_the_trusted_list() {
        let d = own_domains("Ana@Corp.example", "ana@corp.example", &["@billing.example.".into(), "corp.example".into()]);
        assert_eq!(d, vec!["corp.example".to_string(), "billing.example".to_string()]);
        assert!(own_domains("not-an-address", "", &[]).is_empty());
    }

    #[test]
    fn subdomain_of_an_own_domain_is_internal() {
        let now = vec![rule("1", "Vers collègue", cond(), vec![Action::Forward(vec!["a@mail.corp.example".to_string()])])];
        assert!(audit(&own_domains("a@corp.example", "", &[]), Some(&[]), &now).is_empty());
    }

    #[test]
    fn external_forward_added_is_critical() {
        let now = vec![rule("1", "Transfert", cond(), vec![Action::Forward(vec!["x@evil.test".to_string()])])];
        let f = audit(&own(), Some(&[]), &now);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].severity, Severity::Critical);
        assert_eq!(f[0].change, Change::Added);
    }

    #[test]
    fn an_unreadable_target_counts_as_external() {
        let now = vec![rule("1", "X", cond(), vec![Action::Redirect(vec!["not-an-address".to_string()])])];
        let f = audit(&own(), Some(&[]), &now);
        assert_eq!(f[0].severity, Severity::Critical);
        assert!(matches!(&f[0].reasons[0], Reason::ExternalForward { targets } if targets == &["not-an-address".to_string()]));
    }

    #[test]
    fn internal_forward_is_ignored() {
        let now = vec![rule("1", "Vers collègue", cond(), vec![Action::Forward(vec!["a@sub.example.org".to_string()])])];
        assert!(audit(&own(), Some(&[]), &now).is_empty());
    }

    #[test]
    fn first_run_flags_existing_dangerous_rule() {
        let now = vec![rule("1", "Nettoyage", cond(), vec![Action::PermanentDelete])];
        let f = audit(&own(), None, &now);
        assert_eq!(f[0].change, Change::Existing);
        assert_eq!(f[0].severity, Severity::Critical);
    }

    #[test]
    fn unchanged_rule_is_not_reported_twice() {
        let now = vec![rule("1", "Nettoyage", cond(), vec![Action::Delete])];
        assert!(audit(&own(), Some(&now), &now).is_empty());
    }

    #[test]
    fn modified_target_is_reported() {
        let before = vec![rule("1", "Transfert", cond(), vec![Action::Forward(vec!["a@example.org".to_string()])])];
        let after = vec![rule("1", "Transfert", cond(), vec![Action::Forward(vec!["a@evil.test".to_string()])])];
        let f = audit(&own(), Some(&before), &after);
        assert_eq!(f[0].change, Change::Modified);
        assert_eq!(f[0].severity, Severity::Critical);
    }

    #[test]
    fn a_reactivated_rule_is_modified_not_added() {
        let mut off = rule("1", "Nettoyage", cond(), vec![Action::Delete]);
        off.enabled = false;
        let on = rule("1", "Nettoyage", cond(), vec![Action::Delete]);
        let f = audit(&own(), Some(&[off]), &[on]);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].change, Change::Modified);
        assert_eq!(f[0].severity, Severity::Critical);
    }

    #[test]
    fn removed_rule_is_silent() {
        let before = vec![rule("1", "X", cond(), vec![Action::Delete])];
        assert!(audit(&own(), Some(&before), &[]).is_empty());
    }

    #[test]
    fn rss_folder_with_invoice_keyword_escalates() {
        let now = vec![rule(
            "1",
            "Rangement",
            vec![Condition::SubjectContains(vec!["Facture".to_string()])],
            vec![Action::MarkRead, Action::MoveTo("RSS Feeds".to_string())],
        )];
        let f = audit(&own(), Some(&[]), &now);
        assert_eq!(f[0].severity, Severity::Critical);
        assert!(f[0].reasons.contains(&Reason::SilentMove));
    }

    #[test]
    fn suspicious_name_is_a_warning() {
        let now = vec![rule("1", ".", cond(), vec![Action::MarkRead])];
        let f = audit(&own(), Some(&[]), &now);
        assert_eq!(f[0].severity, Severity::Warning);
        assert!(f[0].reasons.contains(&Reason::SuspiciousName));
    }

    #[test]
    fn disabled_rules_are_skipped() {
        let mut r = rule("1", "X", cond(), vec![Action::Delete]);
        r.enabled = false;
        assert!(audit(&own(), None, &[r]).is_empty());
    }

    #[test]
    fn an_unknown_action_is_other_and_makes_the_watch_partial() {
        let now = vec![rule("1", "X", cond(), vec![Action::Other("MarkImportance".into())])];
        assert_eq!(coverage(&now), Coverage::Partial);
        // With no condition the rule matches every message: flagged, and the state says the
        // watch couldn't read everything.
        let with_cond = vec![rule("1", "Rangement", cond(), vec![Action::Other("MarkImportance".into())])];
        let f = audit(&own(), Some(&[]), &with_cond);
        assert!(f.is_empty(), "an unknown action on a tested rule isn't dangerous by itself: {f:?}");
        let no_cond = vec![rule("1", "Rangement", vec![], vec![Action::Other("MarkImportance".into())])];
        let f = audit(&own(), Some(&[]), &no_cond);
        assert!(f.iter().any(|x| x.reasons.contains(&Reason::MatchesEverything)));
    }

    #[test]
    fn an_unsupported_rule_makes_the_watch_partial() {
        let mut r = rule("1", "X", cond(), vec![Action::Delete]);
        r.unsupported = true;
        assert_eq!(coverage(&[r]), Coverage::Partial);
    }

    #[test]
    fn a_forward_is_flagged_even_when_quatrelle_cannot_run_the_rule() {
        // The audit has no `runnable`: a rule Quatrelle can't express still forwards mail.
        // A source whose parser can't say what it does reports Other (and a partial watch)...
        let foreign = crate::organize::ForeignRule {
            account: "a1".into(),
            id: "r1".into(),
            name: "Rangement".into(),
            enabled: true,
            runnable: false,
            rule: None,
            summary: "ForwardToRecipients".into(),
        };
        let r = from_foreign(&foreign);
        assert!(matches!(&r.actions[0], Action::Other(_)));
        assert!(r.unsupported);
        assert_eq!(coverage(std::slice::from_ref(&r)), Coverage::Partial);
        // ...while a raw parse (EWS) knows the targets and flags them critical:
        let raw = Rule {
            id: "r1".into(),
            name: "Rangement".into(),
            enabled: true,
            unsupported: false,
            conditions: vec![],
            actions: vec![Action::Forward(vec!["x@evil.test".into()])],
        };
        let f = audit(&own(), Some(&[]), &[raw]);
        assert_eq!(f[0].severity, Severity::Critical);
    }

    #[test]
    fn from_foreign_maps_a_rule_quatrelle_knows_whole() {
        use crate::organize::{Condition as C, RuleAction as A};
        let foreign = crate::organize::ForeignRule {
            account: "a1".into(),
            id: "s1".into(),
            name: "script".into(),
            enabled: true,
            runnable: true,
            rule: Some(crate::organize::Rule {
                name: "script".into(),
                enabled: true,
                account: None,
                conditions: vec![C::Subject("facture".into())],
                match_all: true,
                actions: vec![A::MoveTo("Archive".into()), A::MarkRead, A::Delete],
                stop: false,
                server: true,
                remote_id: Some("s1".into()),
                priority: None,
                refused: None,
            }),
            summary: "subject facture".into(),
        };
        let r = from_foreign(&foreign);
        assert_eq!(r.conditions, vec![Condition::SubjectContains(vec!["facture".into()])]);
        assert_eq!(r.actions, vec![Action::MoveTo("Archive".into()), Action::MarkRead, Action::Delete]);
        assert!(!r.unsupported);
        assert_eq!(coverage(std::slice::from_ref(&r)), Coverage::Complete);
        let f = audit(&own(), None, &[r]);
        assert!(f[0].reasons.contains(&Reason::Deletes));
        assert!(
            matches!(&f[0].reasons.iter().find(|r| matches!(r, Reason::SensitiveKeywords { .. })), Some(Reason::SensitiveKeywords { keywords }) if keywords.contains(&"facture".to_string()))
        );
    }

    #[test]
    fn finding_keys_are_stable_and_differ_when_the_rule_changes() {
        let now = vec![rule("1", "X", cond(), vec![Action::Delete])];
        let a = audit(&own(), Some(&[]), &now);
        let b = audit(&own(), Some(&[]), &now);
        assert_eq!(a[0].key(), b[0].key());
        let changed = vec![rule("1", "X", cond(), vec![Action::PermanentDelete])];
        let c = audit(&own(), Some(&now), &changed);
        assert_ne!(a[0].key(), c[0].key());
    }

    #[test]
    fn the_documents_round_trip() {
        let doc = WatchDoc {
            schema_version: WATCH_SCHEMA,
            baseline: Some(vec![rule("1", "X", cond(), vec![Action::MarkRead])]),
            last_rules: vec![rule("2", "Y", vec![], vec![Action::Delete])],
            state: WatchState::Partial,
            last_error: None,
            last_audit: 1_800_000_000,
            interval_secs: DEFAULT_INTERVAL_SECS,
            trusted_domains: vec!["corp.example".into()],
            notified: vec!["k".into()],
            findings: audit(&own(), None, &[rule("2", "Y", vec![], vec![Action::Delete])]),
        };
        let json = serde_json::to_string(&doc).unwrap();
        assert_eq!(serde_json::from_str::<WatchDoc>(&json).unwrap(), doc);
        let journal = Journal {
            schema_version: WATCH_SCHEMA,
            entries: vec![JournalEntry {
                at: 1_800_000_000,
                rule_id: "2".into(),
                rule_name: "Y".into(),
                change: Change::Existing,
                severity: Severity::Critical,
                reasons: vec![Reason::Deletes],
                coverage: Coverage::Complete,
            }],
        };
        let json = serde_json::to_string(&journal).unwrap();
        assert_eq!(serde_json::from_str::<Journal>(&json).unwrap(), journal);
        // An empty file / an old document reads as a default one.
        assert_eq!(serde_json::from_str::<WatchDoc>("{}").unwrap(), WatchDoc::default());
    }
}
