// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! The names a data folder keeps its secrets under, and what it may still read of the old ones.
//!
//! Kept in `keychain.json` in the data folder (the user's only, as everything Quatrelle writes):
//! the folder's own id, drawn at random, which starts every entry's name; the folder it was drawn
//! for, so a copy of the folder elsewhere draws its own; and, for the usual folder of an
//! installation from before, the accounts that may still read the names entries had before
//! (`a1|smtp`), less those removed since and the entries forgotten since.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

/// The most accounts, and entries forgotten, the file is read with: far more than anyone has.
const MOST: usize = 4096;
/// The largest names file read.
const FILE_MAX: u64 = 1 << 20;

/// What the file keeps.
#[derive(Serialize, Deserialize, Clone, Default)]
struct Kept {
    /// What starts the name of every entry of this folder's.
    id: String,
    /// The folder the id was drawn for, as the system names it.
    #[serde(default)]
    folder: String,
    /// The accounts (and the app-wide sign-ins, `teams`…) that may read an old name when their
    /// own has nothing: the usual folder's, as they were when it took its names.
    #[serde(default)]
    legacy: Vec<String>,
    /// Old names never read again: their secret was removed since (a sign-out, a key removed).
    #[serde(default)]
    closed: Vec<String>,
}

impl Kept {
    /// Whether it reads as one Quatrelle wrote: an id that can start a name, and no more than
    /// the bounds.
    fn sound(&self) -> bool {
        (16..=128).contains(&self.id.len())
            && self.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            && self.legacy.len() <= MOST
            && self.closed.len() <= MOST
    }
}

/// A data folder's names.
pub(super) struct Names {
    /// Where they're kept; `None`: for this run only (the Windows keychain tests).
    file: Option<PathBuf>,
    kept: Mutex<Kept>,
}

impl Names {
    /// The names of the data folder `folder`, drawn the first time. `usual`: the folder of the
    /// installation's own (not one opened with `--data`), which may read the old names of the
    /// `accounts` it has the first time. `None` when they can't be read or kept: the caller
    /// keeps secrets in memory for this run rather than under names nothing would find again.
    pub(super) fn open(folder: &Path, usual: bool, accounts: &[String], app_wide: &[String]) -> Option<Names> {
        let file = folder.join(super::FILE);
        let here = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf()).to_string_lossy().into_owned();
        let found = match read(&file) {
            Read::Kept(k) => Some(k),
            Read::Missing => None,
            Read::Damaged => {
                let aside = folder.join(format!("{}.damaged", super::FILE));
                if let Err(e) = std::fs::rename(&file, &aside) {
                    log::warn!("the keychain's names in {} are damaged and couldn't be set aside: {e}", file.display());
                    return None;
                }
                log::warn!("the keychain's names in {} were damaged: set aside as {}", file.display(), aside.display());
                None
            }
            Read::Unreadable(e) => {
                log::warn!("the keychain's names in {} can't be read ({e}): passwords are kept for this run only", file.display());
                return None;
            }
        };
        let kept = match found {
            Some(k) if k.folder == here => k,
            // The usual folder keeps its names wherever the system puts it.
            Some(mut k) if usual => {
                k.folder = here;
                if let Err(e) = write(&file, &k) {
                    log::info!("the keychain's names couldn't note the folder's new place: {e}");
                }
                k
            }
            // A copy of another folder (or one moved): names of its own from now on.
            Some(_) | None => {
                let mut legacy = Vec::new();
                // An installation from before (or one whose names were damaged): its accounts,
                // and the app-wide sign-ins it had.
                if usual && !accounts.is_empty() {
                    legacy.extend(accounts.iter().take(MOST).cloned());
                    legacy.extend(app_wide.iter().cloned());
                }
                let id = match quatrelle_net::oauth::secret_token() {
                    Ok(id) => id,
                    Err(e) => {
                        log::warn!("no id could be drawn for the keychain's names ({e}): passwords are kept for this run only");
                        return None;
                    }
                };
                let k = Kept { id, folder: here, legacy, closed: Vec::new() };
                if let Err(e) = write(&file, &k) {
                    log::warn!("the keychain's names couldn't be kept in {} ({e}): passwords are kept for this run only", file.display());
                    return None;
                }
                k
            }
        };
        Some(Names { file: Some(file), kept: Mutex::new(kept) })
    }

    /// Names that start with `id`, for this run only.
    #[cfg(all(test, windows))]
    pub(super) fn for_this_run(id: String) -> Names {
        Names { file: None, kept: Mutex::new(Kept { id, ..Kept::default() }) }
    }

    fn kept(&self) -> std::sync::MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The name `entry` (what it was called before) has in this folder.
    pub(super) fn own(&self, entry: &str) -> String {
        format!("{}|{entry}", self.kept().id)
    }

    /// Whether the old name `entry`, of the account `account`, may be read.
    pub(super) fn may_read_old(&self, account: &str, entry: &str) -> bool {
        let k = self.kept();
        k.legacy.iter().any(|a| a == account) && !k.closed.iter().any(|c| c == entry)
    }

    /// `entry`'s secret was removed: its old name is never read again. `account_gone`: the
    /// account itself was removed, and none of its old names are (a new account given the same
    /// number is someone else).
    pub(super) fn forget(&self, account: &str, entry: &str, account_gone: bool) {
        let mut k = self.kept();
        if !k.legacy.iter().any(|a| a == account) {
            return;
        }
        if account_gone || k.closed.len() >= MOST {
            k.legacy.retain(|a| a != account);
            let mine = format!("{account}|");
            k.closed.retain(|c| !c.starts_with(&mine));
        } else if !k.closed.iter().any(|c| c == entry) {
            k.closed.push(entry.to_string());
        }
        let kept = k.clone();
        drop(k);
        if let Some(file) = &self.file
            && let Err(e) = write(file, &kept)
        {
            log::warn!("the keychain's names couldn't note a secret removed: {e}");
        }
    }
}

enum Read {
    Kept(Kept),
    Missing,
    Damaged,
    Unreadable(String),
}

fn read(file: &Path) -> Read {
    use std::io::Read as _;
    let mut bytes = Vec::new();
    let opened = std::fs::File::open(file).and_then(|f| f.take(FILE_MAX + 1).read_to_end(&mut bytes));
    match opened {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Read::Missing,
        Err(e) => Read::Unreadable(e.to_string()),
        Ok(n) if n as u64 > FILE_MAX => Read::Damaged,
        Ok(_) => match serde_json::from_slice::<Kept>(&bytes) {
            Ok(k) if k.sound() => Read::Kept(k),
            _ => Read::Damaged,
        },
    }
}

fn write(file: &Path, kept: &Kept) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(kept).map_err(|e| e.to_string())?;
    quatrelle_engine::store::write_atomic(file, &bytes).map_err(|e| e.to_string())
}
