// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! The folders kept on disk looked through for the To-Do List and the reminders: what a
//! background read holds of each ([`DiskScan`]), and how the interface waits on it.

use super::*;

/// The folders' disk-read lists behind the To-Do List's and the reminders' look through mail
/// ([`Session::disk_lists`]): only the flagged or reminded messages of a folder are kept, read
/// off the interface thread, bounded, and re-read when a change touches the folder.
pub(crate) struct DiskScan {
    /// Folders read, least recently read first.
    pub order: Vec<(String, String)>,
    /// The flagged or reminded messages of each folder read.
    pub map: HashMap<(String, String), Vec<Summary>>,
    /// Folders known, refreshed by each look-through.
    pub folders: Vec<(String, String)>,
    /// Folders read (or in the memory cache): not read again until a change touches them.
    pub done: HashSet<(String, String)>,
    /// Counts every fill and invalidation, with the mail stamp into [`Session::todo_stamp`].
    pub stamp: u64,
    /// Whether the background reader was started (native only; the web reads per call, so on
    /// wasm it is never read).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub started: bool,
}

impl Session {
    /// The stamp of everything the To-Do List and the reminders read: the mail stamp, with the
    /// disk scan's own (a folder read off the interface thread refreshes the lists too).
    pub fn todo_stamp(&self) -> u64 {
        let disk = self.disk_lists.lock().unwrap_or_else(|e| e.into_inner()).stamp;
        // Both only grow: their sum moves whenever either does (an exclusive or could cancel).
        self.mail_stamp.wrapping_add(disk)
    }

    /// Wait until the background disk read has come to every folder (tests; the interface
    /// just repaints as folders come in). The web reads per call instead, so nothing to wait.
    pub fn wait_disk_scan(&self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut waited = 0;
            while self.disk_scan_running() && waited < 1_000 {
                std::thread::sleep(std::time::Duration::from_millis(10));
                waited += 1;
            }
        }
    }

    /// Whether the background disk read has folders left to read.
    pub fn disk_scan_running(&self) -> bool {
        let g = self.disk_lists.lock().unwrap_or_else(|e| e.into_inner());
        g.folders.iter().any(|k| !g.done.contains(k))
    }

    /// A sync event or a change touched this folder: its disk-read list is stale, read it
    /// again off the interface thread.
    pub(crate) fn disk_folder_changed(&self, account: &str, folder: &str) {
        let mut g = self.disk_lists.lock().unwrap_or_else(|e| e.into_inner());
        let k = (account.to_string(), folder.to_string());
        g.done.remove(&k);
        if g.map.remove(&k).is_some() {
            g.order.retain(|o| *o != k);
            g.stamp = g.stamp.wrapping_add(1);
        }
    }
}
