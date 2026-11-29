// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! An account's worker: a folder's permissions on its Exchange server, read, or written whole and
//! read again, answered with [`Event::FolderPermissions`]. Read on the server each time; nothing
//! of it is kept, and the log says how many entries, never whose.

use quatrelle_model::job::{Permission, PermissionFolder};

use super::*;
use crate::ews_sharing;

impl Worker {
    /// `folder`'s permissions, after writing `set` in place of them when given. A write that fails
    /// is still followed by a read: what's shown is what the server has.
    pub(super) fn folder_permissions(&mut self, ask: u64, folder: PermissionFolder, set: Option<Vec<Permission>>) {
        let account = self.id();
        let kind = folder.kind();
        let connected = if self.conn.is_none() { self.connect().err() } else { None };
        let (read, wrote, error) = match (connected, self.conn.as_ref()) {
            (Some(e), _) => (None, false, Some(e)),
            (None, Some(Conn::Ews(c))) => {
                let target = ews_sharing::target(&folder, |path| self.jstate.mailbox(path).ok().map(str::to_string));
                match target {
                    Err(e) => (None, false, Some(e)),
                    Ok(t) => {
                        let written = set.as_deref().map(|s| c.set_folder_permissions(&t, s));
                        let read = c.folder_permissions(&t);
                        let wrote = matches!(written, Some(Ok(())));
                        match (written, read) {
                            (Some(Err(w)), Ok(r)) => (Some(r), false, Some(w)),
                            (Some(Err(w)), Err(_)) => (None, false, Some(w)),
                            (_, Ok(r)) => (Some(r), wrote, None),
                            (_, Err(e)) => (None, wrote, Some(e)),
                        }
                    }
                }
            }
            (None, Some(Conn::Graph(_))) => {
                (None, false, Some(NetError::No("Microsoft 365's folder permissions aren't read by Quatrelle yet".into())))
            }
            (None, _) => (None, false, Some(NetError::No("only an Exchange server keeps permissions on folders".into()))),
        };
        let entries = read.as_ref().map_or(0, |r| r.entries.len());
        log::info!("{account}: {kind} folder permissions: {entries} entries{}", if wrote { ", after a write" } else { "" });
        let error = error.map(|e| self.broken(e));
        self.sink.emit(Event::FolderPermissions { account, ask, read, wrote, error });
    }
}
