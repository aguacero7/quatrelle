// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! `quatrelle-cli run ID [JSON]`: an engine command run against the cache, then what it queued:
//! changes to mail kept for the next `sync`, calendars subscribed to by their links read, and
//! the network jobs run on their accounts.

use std::collections::HashSet;
use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};

use quatrelle_engine::Session;
use quatrelle_engine::model::job::Secret;
use quatrelle_engine::model::{Event, Job, SyncStatus};
use quatrelle_engine::store::Store;
use quatrelle_net::worker::{MemoryCredentials, Pool};
use serde_json::{Value, json};

use crate::output::progress;
use crate::{Args, password, print};

/// `run ID [JSON]`.
pub(crate) fn run_command(s: &mut Session, store: &Store, args: &Args) -> Result<(), String> {
    let id = args.positional(1).ok_or("run ID [JSON]")?;
    let params: Value = match args.positional(2) {
        Some(p) => serde_json::from_str(&p).map_err(|e| format!("params: {e}"))?,
        None => json!({}),
    };
    print(&s.run(&id, &params).map_err(|e| e.to_string())?);
    // Calendars subscribed to by their links (issue #7) are read now, needing no account's
    // sign-in: what came of each is said.
    let (calendars, jobs): (Vec<Job>, Vec<Job>) = s.take_jobs().into_iter().partition(|j| matches!(j, Job::FetchCalendar { .. }));
    if !calendars.is_empty() {
        let mut pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
        let mut waiting: Vec<String> =
            calendars.iter().filter_map(|j| if let Job::FetchCalendar { calendar, .. } = j { Some(calendar.clone()) } else { None }).collect();
        for j in calendars {
            pool.submit(j);
        }
        let end = Instant::now() + Duration::from_secs(120);
        while !waiting.is_empty() && Instant::now() < end {
            let Some(e) = pool.wait(Duration::from_millis(250)) else { continue };
            if let Event::CalendarFetched { account, calendar, error, unchanged, .. } = &e {
                waiting.retain(|c| c != calendar);
                let (account, calendar) = (account.clone(), calendar.clone());
                let (error, unchanged) = (error.clone(), *unchanged);
                s.apply(e);
                let events = s.pim.get(&account).map_or(0, |p| p.events.iter().filter(|x| x.calendar == calendar).count());
                let name =
                    s.pim.get(&account).and_then(|p| p.calendars.iter().find(|c| c.id == calendar)).map(|c| c.name.clone()).unwrap_or_default();
                match error {
                    Some(e) => errln!("{name}: couldn't be read: {e}"),
                    None if unchanged => errln!("{name}: unchanged, {events} event(s)"),
                    None => errln!("{name}: read, {events} event(s)"),
                }
            }
        }
        if !waiting.is_empty() {
            errln!("{} calendar(s) didn't answer in time", waiting.len());
        }
    }
    let (queued, other) = keep_changes(store, jobs)?;
    if queued > 0 {
        errln!("{queued} change(s) queued for the server: `sync` sends them");
    }
    // Imports, exports and data-file work run in the app, as before: a PST that isn't
    // there would fail here and take the account it opened with it.
    let (other, skipped): (Vec<Job>, Vec<Job>) = other.into_iter().partition(|j| {
        !matches!(
            j,
            Job::ImportPst { .. }
                | Job::StopImport { .. }
                | Job::ResumeImport { .. }
                | Job::ExportPst { .. }
                | Job::CompactDataFile { .. }
                | Job::ReadMessageFile { .. }
        )
    });
    if !skipped.is_empty() {
        errln!("{} import/export job(s) skipped: they run in the app", skipped.len());
    }
    if !other.is_empty() {
        run_network_jobs(s, store, other);
    }
    Ok(())
}

/// Run the network jobs a command queued (an event made pushed to its calendar, an answer to an
/// invitation sent): each account they belong to is started with its password and waited for
/// until it's online, or 45 s, since the pool drops a DAV job whose account has no worker yet;
/// then the jobs go, and what comes back is applied (90 s at most, or 10 s without news).
fn run_network_jobs(s: &mut Session, store: &Store, jobs: Vec<Job>) {
    errln!("running {} network job(s)…", jobs.len());
    let mut pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    pool.opts.parallel = 4;
    let (mut seen, mut waiting) = (HashSet::new(), HashSet::new());
    for j in &jobs {
        let a = j.account().to_string();
        if !seen.insert(a.clone()) {
            continue;
        }
        let Some(cfg) = s.account(&a).map(|x| x.config.clone()) else { continue };
        if cfg.is_local() {
            continue;
        }
        match password(&cfg.email) {
            Ok(pw) => {
                pool.submit(Job::Start { account: cfg, password: Some(Secret(pw)) });
                waiting.insert(a);
            }
            Err(e) => errln!("no password for {a}: {e}"),
        }
    }
    // An account online, or one that won't be (a refused password, a site not trusted), is
    // waited for no longer.
    let started = Instant::now() + Duration::from_secs(45);
    while Instant::now() < started && !waiting.is_empty() {
        let Some(e) = pool.wait(Duration::from_millis(500)) else { continue };
        if let Event::Status { account, status: SyncStatus::Online { .. } | SyncStatus::NeedsPassword { .. } | SyncStatus::NeedsTrust { .. } } = &e {
            waiting.remove(account);
        }
        applied(s, store, &mut pool, e);
    }
    for j in jobs {
        pool.submit(j);
    }
    let end = Instant::now() + Duration::from_secs(90);
    let mut quiet = 0;
    while Instant::now() < end && quiet <= 20 {
        match pool.wait(Duration::from_millis(500)) {
            Some(e) => {
                quiet = 0;
                applied(s, store, &mut pool, e);
            }
            None => quiet += 1,
        }
    }
}

/// An event from the pool: said when it says something, applied to the session, and the jobs
/// that brings handed on (changes to mail kept for `sync`, as `run` keeps them).
fn applied(s: &mut Session, store: &Store, pool: &mut Pool, e: Event) {
    if let Some(p) = progress(&e) {
        errln!("{p}");
    }
    s.apply(e);
    for j in s.take_jobs() {
        if matches!(j, Job::Apply { .. }) {
            if let Err(e) = keep_changes(store, vec![j]) {
                errln!("a change couldn't be kept: {e}");
            }
        } else {
            pool.submit(j);
        }
    }
}

/// Changes to mail (moves, flags, deletions, folders) kept as the app keeps them: made in the
/// cache and queued for the server, which the next `sync` sends (they were dropped before).
/// How many were kept, and how many other jobs (sending, fetching) were left to the app.
fn keep_changes(store: &Store, jobs: Vec<Job>) -> Result<(usize, Vec<Job>), String> {
    let mut queued = 0;
    let mut other = Vec::new();
    for job in jobs {
        match job {
            Job::Apply { account, op } => {
                store.apply_op(&account, &op).map_err(|e| e.to_string())?;
                store.add_op(&account, op).map_err(|e| e.to_string())?;
                queued += 1;
            }
            j => other.push(j),
        }
    }
    Ok((queued, other))
}

#[cfg(test)]
mod tests {
    use super::*;
    use quatrelle_engine::model::job::Op;
    use quatrelle_engine::model::{Flag, MessageKey};

    /// A change made with `run` waits for `sync` instead of being dropped.
    #[test]
    fn changes_made_with_run_are_kept_for_sync() {
        let dir = std::env::temp_dir().join(format!("quatrelle-cli-keep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = Store::open(&dir).unwrap();
        let key = MessageKey { account: "a1".into(), folder: "INBOX".into(), validity: 1, uid: 7 };
        let op = Op::SetFlag { keys: vec![key], flag: Flag::Flagged, on: true, all: false };
        let jobs = vec![Job::Apply { account: "a1".into(), op: op.clone() }, Job::SyncAll { account: "a1".into() }];
        assert_eq!(keep_changes(&store, jobs).unwrap(), (1, vec![Job::SyncAll { account: "a1".into() }]));
        assert_eq!(store.load_ops("a1").unwrap(), vec![op]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
