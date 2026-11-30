// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! The session: Outlook's "Download all", every message not on this computer yet brought onto
//! it a batch at a time, how far it has got, and stopped (Cancel all) with what came kept.

use super::*;

/// Outlook's "Download all": the messages still to bring onto this computer, the ones asked for
/// (a batch at a time) and not answered yet, and how many are done; the account it was asked
/// for (none: every account).
pub(crate) struct DownloadAll {
    keys: Vec<MessageKey>,
    next: usize,
    in_flight: HashSet<MessageKey>,
    done: usize,
    failed: usize,
    pub(crate) account: Option<String>,
}

/// Message sources asked for at once by "Download all": the worker fetches them in order, and
/// each answer asks for the next, so a mailbox of any size doesn't flood the job queue.
const FETCH_BATCH: usize = 32;

impl Session {
    /// Bring every message of an account (or one folder) that isn't on this computer yet, as
    /// Outlook's "Download all": the worker fetches them a batch at a time, and the search has
    /// their words too once they're here. Anything already kept is passed over. What the server
    /// has past what's kept here (mail older than File › Options › Mail keeps, read on the server
    /// as Cached Exchange Mode reads it) is counted and said, never "every message is here"; it
    /// stays on the server (`onServer`).
    pub fn download_all(&mut self, account: Option<&str>, folder: Option<&str>) -> CmdResult {
        let store = self.store.clone().ok_or_else(|| CmdError::Disabled("this mailbox keeps no files on this computer".into()))?;
        let ids: Vec<String> = match account {
            Some(a) => {
                if self.account(a).is_none() {
                    return Err(CmdError::Params(format!("no account `{a}`")));
                }
                vec![a.to_string()]
            }
            None => self.accounts.iter().map(|a| a.config.id.clone()).collect(),
        };
        let mut keys: Vec<MessageKey> = Vec::new();
        // On the servers and not here: past what's kept, or not listed yet.
        let mut left: u64 = 0;
        for id in ids {
            let (folders, server) = {
                let Some(a) = self.account(&id) else { continue };
                // A POP account's mail and a local one's is all here.
                let server = !a.is_local() && a.config.pop.is_none();
                // Not the online archive: it's read on the server, nothing of it is brought here.
                let folders: Vec<String> = match folder {
                    Some(f) if a.folders.iter().any(|x| x.path == f && x.archive) => {
                        return Err(CmdError::Params(format!("`{f}` is in the online archive, which is read on the server")));
                    }
                    Some(f) if a.folders.iter().any(|x| x.path == f) => vec![f.to_string()],
                    Some(f) => return Err(CmdError::Params(format!("no folder `{f}` in account `{id}`"))),
                    None => a.folders.iter().filter(|x| x.selectable && !x.archive).map(|x| x.path.clone()).collect(),
                };
                (folders, server)
            };
            for f in folders {
                let on_server = if server { self.folder(&id, &f).map_or(0, |x| x.total) } else { 0 };
                let st = self.folder_state(&id, &f);
                for m in &st.messages {
                    if !m.flags.deleted && !store.has_body(&m.key) {
                        keys.push(m.key.clone());
                    }
                }
                let listed = u32::try_from(st.messages.len()).unwrap_or(u32::MAX);
                left = left.saturating_add(u64::from(on_server.saturating_sub(listed)));
            }
        }
        let count = left.to_string();
        if keys.is_empty() {
            if left == 0 {
                self.notice("Every message is already on this computer", false);
            } else {
                self.notice_with(
                    "Every message kept on this computer is here: {count} more stay on the server, past what's kept (File › Options › Mail)",
                    &[("count", &count)],
                    false,
                );
            }
            return Ok(serde_json::json!({"total": 0, "onServer": left}));
        }
        let total = keys.len();
        self.download_all = Some(DownloadAll { keys, next: 0, in_flight: HashSet::new(), done: 0, failed: 0, account: account.map(str::to_string) });
        self.pump_download();
        if left == 0 {
            self.notice_with("Downloading {total} messages…", &[("total", &total.to_string())], false);
        } else {
            self.notice_with(
                "Downloading {total} messages… {count} more stay on the server, past what's kept",
                &[("total", &total.to_string()), ("count", &count)],
                false,
            );
        }
        Ok(serde_json::json!({"total": total, "onServer": left}))
    }

    /// How far "Download all" has got: (done, total, failed), or `None` when nothing is going on.
    pub fn download_progress(&self) -> Option<(usize, usize, usize)> {
        self.download_all.as_ref().map(|d| (d.done, d.keys.len(), d.failed))
    }

    /// Keep [`FETCH_BATCH`] sources in flight: one more is asked for as each answer comes back.
    pub(in crate::session) fn pump_download(&mut self) {
        let Some(mut d) = self.download_all.take() else { return };
        while d.in_flight.len() < FETCH_BATCH && d.next < d.keys.len() {
            let key = d.keys[d.next].clone();
            d.next += 1;
            d.in_flight.insert(key.clone());
            self.jobs.push(Job::FetchBody { key });
        }
        if d.next >= d.keys.len() && d.in_flight.is_empty() {
            let (done, failed) = (d.done, d.failed);
            if failed == 0 {
                self.notice_with("{done} messages downloaded", &[("done", &done.to_string())], false);
            } else {
                self.notice_with(
                    "{done} messages downloaded, {failed} failed",
                    &[("done", &done.to_string()), ("failed", &failed.to_string())],
                    true,
                );
            }
        } else {
            self.download_all = Some(d);
        }
    }

    /// A source arrived (or failed): count it when "Download all" asked for it, and ask for the
    /// next one. Sources opened by hand aren't part of the count.
    pub(in crate::session) fn downloaded(&mut self, key: &MessageKey, ok: bool) {
        let counted = self.download_all.as_mut().is_some_and(|d| {
            if d.in_flight.remove(key) {
                d.done += 1;
                if !ok {
                    d.failed += 1;
                }
                true
            } else {
                false
            }
        });
        if counted {
            self.pump_download();
        }
    }
}
