// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! An account's worker: a step of copying a folder within the account ([`Job::CopyFolder`]),
//! answered by [`Event::FolderCopied`]. IMAP: the copy's folder made, then the next batch of
//! the folder's messages copied into it (`UID COPY`), the folder only read (`EXAMINE`);
//! Exchange: the folder and every folder in it copied at once (`CopyFolder`). Nothing is taken
//! from the folder copied, ever: no flag set on it, no message moved or deleted.
//!
//! What is hostile here is the server's answers: a count, a numbering, a list of UIDs. The copy
//! takes [`COPY_BATCH`] messages a step at most, refuses a folder holding more than one copy
//! takes ([`COPY_MAX_MESSAGES`]), stops when the folder is numbered anew, and copies only UIDs
//! after the last one copied (a server answering the same ones again can't make it go round).

use super::*;
use quatrelle_model::job::{COPY_BATCH, COPY_MAX_MESSAGES};

/// A step's fields, as the job gives them.
pub(in crate::worker) struct Step {
    pub ask: u64,
    pub from: String,
    pub to: String,
    pub after: u32,
    pub validity: u32,
    pub expect: u32,
    pub made: bool,
    pub retry: bool,
    pub whole: bool,
    pub messages: bool,
}

/// What a step did.
#[derive(Default)]
struct Done {
    copied: u32,
    last: u32,
    validity: u32,
    made: bool,
    more: bool,
    /// The copy's folder was made by this step: the folders are listed again.
    listed: bool,
}

impl Worker {
    /// A step of a folder copy, answered whether it went or not.
    pub(super) fn copy_folder(&mut self, step: Step) {
        let r = (|| -> Result<Done> {
            if self.conn.is_none() {
                self.connect()?;
            }
            match self.conn.as_ref() {
                Some(Conn::Imap(_)) if !step.whole => self.copy_imap(&step),
                Some(Conn::Ews(_)) if step.whole => self.copy_ews(&step),
                _ => Err(NetError::Refused("this server doesn't copy folders from Quatrelle".into())),
            }
        })();
        let (account, ask, from, to) = (self.id(), step.ask, step.from, step.to);
        let e = match r {
            Ok(d) => {
                if d.listed && !self.relist() {
                    log::warn!("{account}: a folder copy's folder was made; the folders will be listed at the next sync");
                }
                Event::FolderCopied {
                    account,
                    ask,
                    from,
                    to,
                    copied: d.copied,
                    last: d.last,
                    validity: d.validity,
                    made: d.made,
                    more: d.more,
                    error: None,
                    lost: false,
                }
            }
            Err(e) => {
                // The connection gone, the sign-in refused or the server busy: the step goes again
                // once the account is back. A refusal stops the copy.
                let lost = e.is_fatal() || matches!(e, NetError::Auth(_) | NetError::Later(_));
                let error = Some(e.to_string());
                if lost {
                    self.failed(e);
                }
                Event::FolderCopied {
                    account,
                    ask,
                    from,
                    to,
                    copied: 0,
                    last: step.after,
                    validity: step.validity,
                    made: step.made,
                    more: true,
                    error,
                    lost,
                }
            }
        };
        self.sink.emit(e);
    }

    /// IMAP: the copy's folder made at its first step, then the next batch copied into it.
    fn copy_imap(&mut self, step: &Step) -> Result<Done> {
        let c = self.client()?;
        // What the copy's folder holds now, when it's there.
        let there = match c.status(&step.to) {
            Ok((n, _)) => Some(n),
            Err(NetError::No(_)) => None,
            Err(e) => return Err(e),
        };
        let mut done = Done { made: true, validity: step.validity, last: step.after, ..Done::default() };
        let held = match there {
            Some(n) if step.made => n,
            // Made by the step before this one, whose answer was lost: listed again, as it is
            // listed once made.
            Some(n) if step.retry => {
                done.listed = true;
                n
            }
            Some(_) => return Err(NetError::No("there is already a folder of that name there".into())),
            None if step.made => return Err(NetError::No("the copy's folder is gone from the server".into())),
            None => {
                c.create(&step.to)?;
                done.listed = true;
                0
            }
        };
        if !step.messages {
            return Ok(done);
        }
        let info = c.select(&step.from, true)?;
        if step.validity != 0 && info.validity != step.validity {
            return Err(NetError::No("the folder copied was numbered anew by its server".into()));
        }
        done.validity = info.validity;
        if step.after == 0 && u64::from(info.exists) > COPY_MAX_MESSAGES {
            return Err(NetError::No(format!("its {} messages are more than one copy takes ({COPY_MAX_MESSAGES})", info.exists)));
        }
        let uids: Vec<u32> = if info.exists == 0 {
            Vec::new()
        } else {
            c.uid_search(&format!("UID {}:*", step.after.saturating_add(1)))?.into_iter().filter(|u| *u > step.after).collect()
        };
        // Tried again: what landed before the connection went (a copy is all or nothing, so the
        // copy's folder holding more than before means the batch before landed whole). Counted,
        // and nothing copied this step.
        let landed = if step.retry { usize::try_from(held.saturating_sub(step.expect)).unwrap_or(usize::MAX).min(uids.len()) } else { 0 };
        let batch: Vec<u32> = if landed > 0 { uids.iter().copied().take(landed).collect() } else { uids.iter().copied().take(COPY_BATCH).collect() };
        if landed == 0 && !batch.is_empty() {
            c.uid_copy(&crate::imap::uid_set(&batch), &step.to)?;
        }
        done.copied = u32::try_from(batch.len()).unwrap_or(u32::MAX);
        done.last = batch.last().copied().unwrap_or(step.after);
        done.more = uids.len() > batch.len();
        Ok(done)
    }

    /// Exchange: the folder and every folder in it at once, into the copy's parent. Tried again,
    /// the folders listed say first whether the copy was made before the connection went.
    fn copy_ews(&mut self, step: &Step) -> Result<Done> {
        if step.retry && self.relist() && self.folders.iter().any(|f| f.path == step.to) {
            return Ok(Done { made: true, ..Done::default() });
        }
        let Some(Conn::Ews(c)) = self.conn.as_ref() else { return Err(NetError::Closed("not connected".into())) };
        crate::ews::copy_folder(c, &self.jstate, &step.from, &step.to)?;
        Ok(Done { made: true, listed: true, ..Done::default() })
    }
}
