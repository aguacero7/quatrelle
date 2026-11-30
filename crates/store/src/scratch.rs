// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! The store: where Quatrelle keeps its data, and the folders of its own for the files it hands
//! to other apps (attachments opened, pictures and video frames made of them).

use crate::*;

/// The app folder (the account list, the app's state): the per-user one
/// ([`location::base_root`]); `QUATRELLE_DATA` overrides it. The accounts' data files are in
/// [`location::files_dir`].
pub fn default_root() -> Option<PathBuf> {
    if let Some(d) = env_data_dir() {
        return Some(d);
    }
    location::base_root()
}

/// Where `QUATRELLE_DATA` says to keep everything, when it does; the fork's old variable is
/// still read, so a start script written before the rename keeps working.
pub fn env_data_dir() -> Option<PathBuf> {
    let set = |name: &str| std::env::var_os(name).filter(|d| !d.is_empty()).map(PathBuf::from);
    set("QUATRELLE_DATA").or_else(|| set(legacy::OLD_DATA_VAR))
}

/// A folder of this user's own for files Quatrelle hands to other apps (an attachment opened with
/// its app, a video's frames): `name` inside it, made when missing. Not the shared temporary
/// folder on Linux and the BSDs, where `/tmp` is everyone's: a folder of a predictable name there
/// could be made first by another user, who could then read the attachments put in it or plant
/// links that a write would follow (PdfCraft and GridCraft found). There it is under
/// `$XDG_RUNTIME_DIR` (the user's own, 0700) or the user's cache folder, owner-only. Windows' and
/// macOS's temporary folders are the user's already. `None` in the browser, or when it can't be
/// made.
#[cfg(not(target_arch = "wasm32"))]
pub fn scratch_dir(name: &str) -> Option<PathBuf> {
    let dir = if cfg!(all(unix, not(target_os = "macos"))) {
        let base = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(dirs::cache_dir)?;
        let own = base.join("quatrelle");
        fs::create_dir_all(&own).ok()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&own, fs::Permissions::from_mode(0o700)).ok()?;
        }
        own.join(name)
    } else {
        std::env::temp_dir().join(format!("quatrelle-{name}"))
    };
    fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// No files in the browser.
#[cfg(target_arch = "wasm32")]
pub fn scratch_dir(_name: &str) -> Option<PathBuf> {
    None
}

/// The [`scratch_dir`]s Quatrelle puts mail in: attachments opened with other apps, and the
/// pictures and video frames made of them; and the pictures pasted in a Teams conversation's box.
pub const SCRATCH: [&str; 4] = ["open", "thumbs", "frames", "teams"];

/// Remove what's in the [`SCRATCH`] folders (issue #4: nothing of an online-only account, or a
/// portable copy, stays behind). A file another app still has open stays.
pub fn clear_scratch() {
    for name in SCRATCH {
        if let Some(dir) = scratch_dir(name) {
            let _ = fs::remove_dir_all(&dir);
        }
    }
}

/// How long a picture pasted in a Teams conversation's box is kept in its [`scratch_dir`] past
/// its last change, across restarts: a message still waiting in the outbox may name it (one too
/// big to go inside its message goes up as a file, read from there when its turn comes).
pub const PASTED_KEPT: std::time::Duration = std::time::Duration::from_secs(7 * 86_400);
/// The most entries of a folder [`remove_older`] looks at.
#[cfg(not(target_arch = "wasm32"))]
const REMOVE_OLDER_MAX: usize = 100_000;

/// Remove the files of `dir` last changed before `now` less `older_than`: not the folders in it,
/// nor what a link points to, nor `dir` itself; at most [`REMOVE_OLDER_MAX`] entries looked at.
/// How many went.
#[cfg(not(target_arch = "wasm32"))]
pub fn remove_older(dir: &Path, older_than: std::time::Duration, now: std::time::SystemTime) -> usize {
    let (Some(before), Ok(entries)) = (now.checked_sub(older_than), fs::read_dir(dir)) else { return 0 };
    let mut gone = 0;
    for e in entries.take(REMOVE_OLDER_MAX).flatten() {
        // The entry's own (a link isn't followed): a file, changed before then.
        let old = e.metadata().ok().filter(fs::Metadata::is_file).and_then(|m| m.modified().ok()).is_some_and(|t| t < before);
        if old && fs::remove_file(e.path()).is_ok() {
            gone += 1;
        }
    }
    gone
}
