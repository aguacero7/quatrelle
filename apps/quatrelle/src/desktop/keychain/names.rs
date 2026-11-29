// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! The names a data folder other than the usual one keeps its secrets under.
//!
//! Kept in `keychain.json` in the data folder (the user's only, as everything Quatrelle writes):
//! the folder's own id, drawn at random, which starts every entry's name; and the folder it was
//! drawn for, so a copy of the folder elsewhere draws its own. The usual folder has no such file:
//! its entries keep the names they have always had (`keychain.rs`).

use std::path::Path;

use serde::{Deserialize, Serialize};

/// The largest names file read.
const FILE_MAX: u64 = 1 << 20;

/// What the file keeps.
#[derive(Serialize, Deserialize)]
struct Kept {
    /// What starts the name of every entry of this folder's.
    id: String,
    /// The folder the id was drawn for, as the system names it.
    #[serde(default)]
    folder: String,
}

impl Kept {
    /// Whether it reads as one Quatrelle wrote: an id that can start a name.
    fn sound(&self) -> bool {
        (16..=128).contains(&self.id.len()) && self.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    }
}

/// A data folder's names.
pub(super) struct Names {
    id: String,
}

impl Names {
    /// The names of the data folder `folder`, drawn the first time, and again when the file was
    /// drawn for another folder (a copy) or is damaged (set aside). `None` when they can't be read
    /// or kept: the caller keeps secrets in memory for this run rather than under names nothing
    /// would find again.
    pub(super) fn open(folder: &Path) -> Option<Names> {
        let file = folder.join(super::FILE);
        let here = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf()).to_string_lossy().into_owned();
        match read(&file) {
            Read::Kept(k) if k.folder == here => return Some(Names { id: k.id }),
            // A copy of another folder (or one moved): names of its own from now on.
            Read::Kept(_) | Read::Missing => {}
            Read::Damaged => {
                let aside = folder.join(format!("{}.damaged", super::FILE));
                if let Err(e) = std::fs::rename(&file, &aside) {
                    log::warn!("the keychain's names in {} are damaged and couldn't be set aside: {e}", file.display());
                    return None;
                }
                log::warn!("the keychain's names in {} were damaged: set aside as {}", file.display(), aside.display());
            }
            Read::Unreadable(e) => {
                log::warn!("the keychain's names in {} can't be read ({e}): passwords are kept for this run only", file.display());
                return None;
            }
        }
        let id = match quatrelle_net::oauth::secret_token() {
            Ok(id) => id,
            Err(e) => {
                log::warn!("no id could be drawn for the keychain's names ({e}): passwords are kept for this run only");
                return None;
            }
        };
        let kept = Kept { id, folder: here };
        if let Err(e) = write(&file, &kept) {
            log::warn!("the keychain's names couldn't be kept in {} ({e}): passwords are kept for this run only", file.display());
            return None;
        }
        Some(Names { id: kept.id })
    }

    /// The name `entry` (what it's called in the usual folder) has in this folder.
    pub(super) fn own(&self, entry: &str) -> String {
        format!("{}|{entry}", self.id)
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
