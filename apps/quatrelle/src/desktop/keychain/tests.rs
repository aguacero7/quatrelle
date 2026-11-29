// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! The keychain's names, against a keychain held in memory: never this computer's own.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::*;

/// A keychain in memory, shared by the folders of a test as the system's is, that notes what was
/// asked of it.
#[derive(Default)]
struct Held {
    kept: Mutex<BTreeMap<(String, String), String>>,
    asked: Mutex<Vec<String>>,
}

impl Held {
    fn put(&self, service: &str, user: &str, secret: &str) {
        self.kept.lock().unwrap().insert((service.into(), user.into()), secret.into());
    }
    fn has(&self, service: &str, user: &str) -> bool {
        self.kept.lock().unwrap().contains_key(&(service.to_string(), user.to_string()))
    }
    /// The entries anything was asked of.
    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

struct Shared(Arc<Held>);

impl Vault for Shared {
    fn load(&self, service: &str, user: &str) -> Option<String> {
        self.0.asked.lock().unwrap().push(format!("{service}/{user}"));
        self.0.kept.lock().unwrap().get(&(service.to_string(), user.to_string())).cloned()
    }
    fn store(&self, service: &str, user: &str, secret: &str) -> Result<(), String> {
        self.0.asked.lock().unwrap().push(format!("{service}/{user}"));
        self.0.put(service, user, secret);
        Ok(())
    }
    fn remove(&self, service: &str, user: &str) {
        self.0.asked.lock().unwrap().push(format!("{service}/{user}"));
        self.0.kept.lock().unwrap().remove(&(service.to_string(), user.to_string()));
    }
}

static SERIAL: AtomicUsize = AtomicUsize::new(0);

/// A data folder of the test's own, removed when it ends.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Folder {
        let n = SERIAL.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("quatrelle-keychain-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Folder(dir)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn account(id: &str, email: &str) -> AccountConfig {
    let mut a = AccountConfig::guess(email);
    a.id = id.into();
    a
}

fn open(folder: &Folder, usual: bool, accounts: &[&str], held: &Arc<Held>) -> Keychain {
    let ids: Vec<String> = accounts.iter().map(|s| s.to_string()).collect();
    Keychain::open(folder.path(), usual, &ids, Box::new(Shared(held.clone()))).expect("the folder's names")
}

/// The flaw this guards against: two data folders (the usual one and one opened with `--data`)
/// whose accounts are both `a1` shared `a1|smtp`, `a1|smime` and the password's entry, so one
/// replaced the other's, and removing the account in one removed the other's secrets.
#[test]
fn two_folders_with_an_a1_keep_their_own_secrets() {
    let held = Arc::new(Held::default());
    let (one, two) = (Folder::new(), Folder::new());
    let first = open(&one, true, &["a1"], &held);
    let second = open(&two, false, &["a1"], &held);
    // The same address in both, so even the password's entry was the same one.
    let (a, b) = (account("a1", "me@one.example"), account("a1", "me@one.example"));
    first.set(&a, "first password").unwrap();
    first.set_smtp(&a, "first smtp").unwrap();
    first.set_secret(&a, "smime", "first key").unwrap();
    second.set(&b, "second password").unwrap();
    second.set_smtp(&b, "second smtp").unwrap();
    second.set_secret(&b, "smime", "second key").unwrap();
    assert_eq!(first.get(&a).as_deref(), Some("first password"), "not replaced by the other folder's");
    assert_eq!(first.get_smtp(&a).as_deref(), Some("first smtp"));
    assert_eq!(first.get_secret(&a, "smime").as_deref(), Some("first key"));
    // The account removed in the second folder, as `Job::Remove` does.
    second.delete(&b);
    second.delete_smtp(&b);
    second.delete_secret(&b, "smime");
    assert_eq!(first.get(&a).as_deref(), Some("first password"), "the other folder's secrets stay");
    assert_eq!(first.get_smtp(&a).as_deref(), Some("first smtp"));
    assert_eq!(first.get_secret(&a, "smime").as_deref(), Some("first key"));
    assert_eq!(second.get_smtp(&b), None, "and its own went");
    // And the other way round.
    first.delete(&a);
    first.delete_smtp(&a);
    first.delete_secret(&a, "smime");
    second.set_smtp(&b, "second again").unwrap();
    assert_eq!(first.get_smtp(&a), None);
    assert_eq!(second.get_smtp(&b).as_deref(), Some("second again"));
}

/// The usual folder of an installation from before: what it kept under the old names (and the
/// fork's) is read when its own names have nothing, copied under them, and never removed: an
/// older version may still need it. A secret removed since is not read from them again.
#[test]
fn the_usual_folder_takes_its_old_names_over_and_never_removes_them() {
    let held = Arc::new(Held::default());
    let folder = Folder::new();
    let a = account("a1", "me@one.example");
    let b = account("a2", "me@two.example");
    let password = format!("a1|{}|{}", a.username, a.imap.host);
    held.put(SERVICE, &password, "old password");
    held.put(SERVICE, "a1|smtp", "old smtp");
    held.put(SERVICE, "a1|smime", "old key");
    held.put(SERVICE, "teams|refresh", "old sign-in");
    held.put(OLD_SERVICE, &format!("a2|{}|{}", b.username, b.imap.host), "fork's password");
    let k = open(&folder, true, &["a1", "a2"], &held);
    assert_eq!(k.get(&a).as_deref(), Some("old password"));
    assert_eq!(k.get_smtp(&a).as_deref(), Some("old smtp"));
    assert_eq!(k.get_secret(&a, "smime").as_deref(), Some("old key"));
    assert_eq!(k.get(&b).as_deref(), Some("fork's password"));
    let teams = quatrelle_net::teams::keyring();
    assert_eq!(k.get_secret(&teams, "refresh").as_deref(), Some("old sign-in"));
    // Copied under the folder's own names, the old ones left as they were.
    let held_now = held.kept.lock().unwrap().clone();
    assert_eq!(held_now.values().filter(|v| *v == "old smtp").count(), 2, "copied: {held_now:?}");
    assert!(held.has(SERVICE, "a1|smtp") && held.has(SERVICE, &password) && held.has(SERVICE, "a1|smime"));
    assert!(held.has(OLD_SERVICE, &format!("a2|{}|{}", b.username, b.imap.host)), "the fork's is kept too");
    // Read next time from its own names, even with the old ones gone.
    held.kept.lock().unwrap().remove(&(SERVICE.to_string(), "a1|smtp".to_string()));
    let again = open(&folder, true, &["a1", "a2"], &held);
    assert_eq!(again.get_smtp(&a).as_deref(), Some("old smtp"));
    held.put(SERVICE, "a1|smtp", "old smtp");
    // Signing out of Teams sticks: the old sign-in isn't read again, now or at the next start.
    again.delete_secret(&teams, "refresh");
    assert_eq!(again.get_secret(&teams, "refresh"), None);
    assert!(held.has(SERVICE, "teams|refresh"), "never removed");
    assert_eq!(open(&folder, true, &["a1", "a2"], &held).get_secret(&teams, "refresh"), None);
    // The account removed: its old entries stay, and are never read again, not even by a new
    // account given the same number (with another address and server).
    again.delete(&a);
    again.delete_smtp(&a);
    again.delete_secret(&a, "smime");
    assert!(held.has(SERVICE, "a1|smtp") && held.has(SERVICE, &password) && held.has(SERVICE, "a1|smime"));
    let after = open(&folder, true, &["a2"], &held);
    let newcomer = account("a1", "someone@three.example");
    assert_eq!(after.get(&a), None);
    assert_eq!(after.get_smtp(&newcomer), None, "the removed account's password isn't handed to the next a1");
    assert_eq!(after.get_secret(&newcomer, "smime"), None);
    assert_eq!(after.get(&b).as_deref(), Some("fork's password"), "the other account's still read");
}

/// Accounts the usual folder didn't have when it took its names never read old ones: an `a3`
/// added since isn't handed what an older version kept for another `a3`.
#[test]
fn an_account_added_since_reads_no_old_name() {
    let held = Arc::new(Held::default());
    let folder = Folder::new();
    held.put(SERVICE, "a3|smtp", "someone else's");
    let k = open(&folder, true, &["a1"], &held);
    assert_eq!(k.get_smtp(&account("a3", "new@one.example")), None);
    // A new installation's usual folder has nothing to take over, not even the sign-ins.
    let fresh = Folder::new();
    held.put(SERVICE, "teams|refresh", "someone else's sign-in");
    let k = open(&fresh, true, &[], &held);
    assert_eq!(k.get_secret(&quatrelle_net::teams::keyring(), "refresh"), None);
}

/// Any other folder (`--data`) never reads, writes or removes an old name: at worst it asks for
/// a password once.
#[test]
fn another_folder_never_touches_an_old_name() {
    let held = Arc::new(Held::default());
    let folder = Folder::new();
    let a = account("a1", "me@one.example");
    held.put(SERVICE, &format!("a1|{}|{}", a.username, a.imap.host), "usual password");
    held.put(SERVICE, "a1|smtp", "usual smtp");
    held.put(SERVICE, "a1|smime", "usual key");
    held.put(OLD_SERVICE, "a1|smtp", "fork's smtp");
    let k = open(&folder, false, &["a1"], &held);
    assert_eq!(k.get(&a), None);
    assert_eq!(k.get_smtp(&a), None);
    assert_eq!(k.get_secret(&a, "smime"), None);
    k.set_smtp(&a, "mine").unwrap();
    k.delete(&a);
    k.delete_smtp(&a);
    k.delete_secret(&a, "smime");
    let old = ["a1|", "teams|", "webex|", "language-model|"];
    let touched: Vec<String> =
        held.asked().into_iter().filter(|e| old.iter().any(|o| e.split_once('/').is_some_and(|(_, u)| u.starts_with(o)))).collect();
    assert!(touched.is_empty(), "old names asked: {touched:?}");
    assert_eq!(held.kept.lock().unwrap().len(), 4, "the usual folder's are all there");
}

/// A folder copied (or moved) elsewhere takes names of its own: what's done in the copy never
/// reaches the folder it was copied from.
#[test]
fn a_copied_folder_takes_names_of_its_own() {
    let held = Arc::new(Held::default());
    let (from, copy) = (Folder::new(), Folder::new());
    let a = account("a1", "me@one.example");
    open(&from, false, &["a1"], &held).set_smtp(&a, "original").unwrap();
    std::fs::copy(from.path().join(FILE), copy.path().join(FILE)).unwrap();
    let copied = open(&copy, false, &["a1"], &held);
    assert_eq!(copied.get_smtp(&a), None, "the original's secrets aren't read");
    copied.set_smtp(&a, "copy").unwrap();
    copied.delete_smtp(&a);
    assert_eq!(open(&from, false, &["a1"], &held).get_smtp(&a).as_deref(), Some("original"));
    // The usual folder keeps its names wherever it is (its place can change with the system's).
    let usual = Folder::new();
    open(&usual, true, &["a1"], &held).set_smtp(&a, "usual").unwrap();
    let moved = Folder::new();
    std::fs::copy(usual.path().join(FILE), moved.path().join(FILE)).unwrap();
    assert_eq!(open(&moved, true, &["a1"], &held).get_smtp(&a).as_deref(), Some("usual"));
}

/// A damaged names file is set aside, never fatal: the folder takes new names (and, the usual
/// one, its old names again for the accounts it has).
#[test]
fn a_damaged_names_file_is_set_aside() {
    let held = Arc::new(Held::default());
    let folder = Folder::new();
    held.put(SERVICE, "a1|smtp", "old smtp");
    std::fs::write(folder.path().join(FILE), b"{ not json").unwrap();
    let k = open(&folder, true, &["a1"], &held);
    assert_eq!(k.get_smtp(&account("a1", "me@one.example")).as_deref(), Some("old smtp"));
    assert!(folder.path().join(format!("{FILE}.damaged")).exists(), "set aside");
    assert!(std::fs::read(folder.path().join(FILE)).is_ok_and(|b| serde_json::from_slice::<serde_json::Value>(&b).is_ok()));
    // Junk of every sort reads as a damaged file too, never a crash.
    for junk in [&b"[]"[..], b"{\"id\":7}", b"{\"id\":\"\"}", b"{\"id\":\"x|y\",\"legacy\":\"a1\"}", b"\xff\xfe"] {
        std::fs::write(folder.path().join(FILE), junk).unwrap();
        assert!(Keychain::open(folder.path(), false, &[], Box::new(Shared(held.clone()))).is_some());
    }
}

/// What Quatrelle writes is readable by the user only.
#[cfg(unix)]
#[test]
fn the_names_file_is_the_users_only() {
    use std::os::unix::fs::PermissionsExt;
    let held = Arc::new(Held::default());
    let folder = Folder::new();
    open(&folder, false, &[], &held);
    let mode = std::fs::metadata(folder.path().join(FILE)).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
}
