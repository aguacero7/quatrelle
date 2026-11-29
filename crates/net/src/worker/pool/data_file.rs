// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! An account's data file, on threads of their own: exported to an Outlook data file, compacted
//! (Compact Now), its folders' sizes added up.

use quatrelle_store::CompactStep;

use super::*;

impl Pool {
    /// Export to a data file on a thread of its own.
    pub(super) fn export_pst(&mut self, account: String, path: String, name: String, marks: quatrelle_model::organize::ExportMarks) {
        let sink = self.sink.clone();
        let store = self.store.clone();
        let edits = self.edits.clone();
        let spawned = std::thread::Builder::new().name("mail-export".into()).spawn(move || {
            // With the changes made just before it, waited for here rather than on the window's
            // thread (they're written on the edit writer's).
            edits_written(edits);
            let mut progress = |messages| {
                sink.emit(Event::Exported {
                    account: account.clone(),
                    messages,
                    skipped: 0,
                    already: 0,
                    occurrences: 0,
                    replaced: 0,
                    done: false,
                    error: None,
                })
            };
            let event = match crate::pst_export::export(&store, &account, &name, std::path::Path::new(&path), &marks, &mut progress) {
                Ok(done) => Event::Exported {
                    account,
                    messages: done.messages,
                    skipped: done.skipped,
                    already: done.already,
                    occurrences: done.occurrences,
                    replaced: done.pim_replaced,
                    done: true,
                    error: None,
                },
                Err(e) => Event::Exported { account, messages: 0, skipped: 0, already: 0, occurrences: 0, replaced: 0, done: true, error: Some(e) },
            };
            sink.emit(event);
        });
        if let Err(e) = spawned {
            self.sink.emit(Event::Notice { account: String::new(), message: format!("export: {e}") });
        }
    }

    /// Compact Now, on a thread of its own: attachments an earlier version kept uncompressed made
    /// smaller first, in short batches the account goes on being read and written between (it
    /// can be stopped anywhere, by a sleep or a kill, and the next one goes on from there); then
    /// the file compacted in place (a minute for 40 GB), whatever else wants it waiting for it
    /// but the window's reads. Each step is told as it goes.
    pub(super) fn compact(&mut self, account: String) {
        let sink = self.sink.clone();
        let store = self.store.clone();
        let spawned = std::thread::Builder::new().name("compact".into()).spawn(move || {
            // While attachments are made smaller the file may grow by its size (redb doubles a
            // file under 4 GiB as it grows) before the compaction gives it back: without that
            // room on its drive, it's only compacted.
            let room = store.data_file(&account).is_none_or(|f| room_to_grow(&f));
            let mut told = std::time::Instant::now();
            let mut progress = |step: CompactStep| {
                let (in_place, done, total) = match step {
                    CompactStep::Recompressing(w) => (false, w.done, w.total),
                    CompactStep::Compacting => (true, 0, 0),
                };
                // At most a few times a second, but the first and the last of each step.
                if in_place || done == 0 || done >= total || told.elapsed() >= std::time::Duration::from_millis(200) {
                    told = std::time::Instant::now();
                    sink.emit(Event::CompactProgress { account: account.clone(), in_place, done, total });
                }
            };
            // Whatever happens, it ends told: the window's veil and Compact Now's button wait for it.
            let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                store.compact_now(&account, room, &std::sync::atomic::AtomicBool::new(false), &mut progress)
            }));
            let done = done.unwrap_or_else(|_| {
                Err(quatrelle_store::StoreError::Io { path: account.clone(), source: std::io::Error::other("compacting stopped unexpectedly") })
            });
            let no_room = !room;
            let done = match done {
                Ok(Some(c)) => {
                    let recompressed = c.recompressed.before.saturating_sub(c.recompressed.after);
                    Event::Compacted { account, before: c.before, after: c.after, recompressed, no_room, error: None }
                }
                Ok(None) => {
                    Event::Compacted { account, before: 0, after: 0, recompressed: 0, no_room, error: Some("this account has no data file".into()) }
                }
                Err(e) => Event::Compacted { account, before: 0, after: 0, recompressed: 0, no_room, error: Some(e.to_string()) },
            };
            sink.emit(done);
        });
        if let Err(e) = spawned {
            log::warn!("compact: {e}");
        }
    }

    /// Each folder's size on this computer, worked out on a thread of its own (a big data file
    /// has hundreds of thousands of entries to add up).
    pub(super) fn local_sizes(&mut self, account: String) {
        let sink = self.sink.clone();
        let store = self.store.clone();
        let spawned = std::thread::Builder::new().name("folder-sizes".into()).spawn(move || {
            let done = match store.folder_sizes(&account) {
                Ok(folders) => Event::FolderSizes { account, server: false, folders, quota: None, error: None },
                Err(e) => Event::FolderSizes { account, server: false, folders: Vec::new(), quota: None, error: Some(e.to_string()) },
            };
            sink.emit(done);
        });
        if let Err(e) = spawned {
            log::warn!("folder sizes: {e}");
        }
    }
}

/// Whether the drive a data file is on has room for it to grow by its size, and a gigabyte to
/// spare (Compact Now makes attachments smaller only then). A drive that can't be read is taken
/// to have it: writes that fail stop that step, and the file is compacted all the same.
fn room_to_grow(file: &std::path::Path) -> bool {
    let size = std::fs::metadata(file).map_or(0, |m| m.len());
    let Some(dir) = file.parent() else { return true };
    match fs4::statvfs(dir) {
        Ok(stats) => stats.available_space() >= size.saturating_add(1 << 30),
        Err(_) => true,
    }
}
