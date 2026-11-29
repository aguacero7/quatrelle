// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! Passwords and sign-ins in the system keychain, under the app's own name and the data
//! folder's.
//!
//! Every entry's name starts with an id of the data folder's own, drawn at random and kept in it
//! (`names.rs`): two folders whose accounts are both `a1` (the usual one and one opened with
//! `--data`) never read, replace or remove each other's secrets. Before, an entry was named after
//! the account alone (`a1|smtp`). The usual folder of an installation from before still reads
//! those old names when its own have nothing, for the accounts it had then, copies them under its
//! own, and never removes one: an older version may still need it. Any other folder never reads,
//! writes or removes an old name; at worst it asks for a password once.

use std::path::Path;
use std::sync::Arc;

use quatrelle_engine::model::AccountConfig;
use quatrelle_net::worker::{Credentials, MemoryCredentials};

use crate::secrets;

mod names;
#[cfg(test)]
mod tests;

/// Where secrets are kept: the system's keychain in the app, memory in the tests.
pub(crate) trait Vault: Send + Sync {
    fn load(&self, service: &str, user: &str) -> Option<String>;
    fn store(&self, service: &str, user: &str, secret: &str) -> Result<(), String>;
    fn remove(&self, service: &str, user: &str);
}

/// The system keychain (Windows Credential Manager, macOS Keychain, Secret Service).
struct System;

impl Vault for System {
    fn load(&self, service: &str, user: &str) -> Option<String> {
        secrets::load(service, user)
    }
    fn store(&self, service: &str, user: &str, secret: &str) -> Result<(), String> {
        secrets::store(service, user, secret)
    }
    fn remove(&self, service: &str, user: &str) {
        secrets::remove(service, user)
    }
}

/// Passwords in the system keychain, under the names of one data folder.
pub(crate) struct Keychain {
    vault: Box<dyn Vault>,
    names: names::Names,
}

pub(crate) const SERVICE: &str = "Quatrelle";

/// The data folder's file of names.
const FILE: &str = "keychain.json";

/// The fork's keychain service, read as an old name.
const OLD_SERVICE: &str = quatrelle_engine::store::legacy::OLD_KEYCHAIN;

/// The keychain entry an account's password or sign-in is kept under (before the folder's id).
fn entry(a: &AccountConfig) -> String {
    format!("{}|{}|{}", a.id, a.username, a.imap.host)
}

/// The outgoing server's own password, for an account whose SMTP sign-in is its own.
fn smtp_entry(a: &AccountConfig) -> String {
    format!("{}|smtp", a.id)
}

/// Another secret of the account's.
fn secret_entry(a: &AccountConfig, what: &str) -> String {
    format!("{}|{what}", a.id)
}

/// The credentials of the data folder `folder`: memory only for a portable Quatrelle (never the
/// system's keychain), and when the folder's names can't be kept; the keychain otherwise.
/// `usual`: the installation's own folder, which may take its old names over for `accounts`.
pub(crate) fn credentials(folder: &Path, portable: bool, usual: bool, accounts: &[String]) -> Arc<dyn Credentials> {
    if portable {
        return Arc::new(MemoryCredentials::default());
    }
    match Keychain::open(folder, usual, accounts, Box::new(System)) {
        Some(k) => Arc::new(k),
        None => Arc::new(MemoryCredentials::default()),
    }
}

impl Keychain {
    /// The keychain under the names of the data folder `folder` (see [`credentials`]).
    pub(crate) fn open(folder: &Path, usual: bool, accounts: &[String], vault: Box<dyn Vault>) -> Option<Keychain> {
        // The app-wide sign-ins, kept as an account's secrets.
        let app_wide = [quatrelle_net::teams::keyring().id, quatrelle_net::webex::keyring().id, quatrelle_net::llm::keyring().id];
        Some(Keychain { vault, names: names::Names::open(folder, usual, accounts, &app_wide)? })
    }

    /// The system keychain, under names that start with `id`, for this run only.
    #[cfg(all(test, windows))]
    fn for_this_run(id: String) -> Keychain {
        Keychain { vault: Box::new(System), names: names::Names::for_this_run(id) }
    }

    /// `entry`'s secret: under the folder's own name, or (the usual folder's accounts from
    /// before) its old name, or the fork's, then copied under its own.
    fn read(&self, account: &str, entry: &str) -> Option<String> {
        let own = self.names.own(entry);
        if let Some(s) = self.vault.load(SERVICE, &own) {
            return Some(s);
        }
        if !self.names.may_read_old(account, entry) {
            return None;
        }
        let old = self.vault.load(SERVICE, entry).or_else(|| self.vault.load(OLD_SERVICE, entry))?;
        if let Err(e) = self.vault.store(SERVICE, &own, &old) {
            log::info!("a secret kept under its old name couldn't be copied under the folder's: {e}");
        }
        Some(old)
    }

    fn write(&self, entry: &str, secret: &str) -> Result<(), String> {
        self.vault.store(SERVICE, &self.names.own(entry), secret)
    }

    /// Remove `entry`'s secret: the folder's own only; its old name is never read again.
    fn forget(&self, account: &str, entry: &str, account_gone: bool) {
        self.vault.remove(SERVICE, &self.names.own(entry));
        self.names.forget(account, entry, account_gone);
    }
}

// Kept whatever their length (`secrets.rs`): a Microsoft 365 sign-in is longer than one Windows
// Credential Manager entry holds (issue #5).
impl Credentials for Keychain {
    fn get(&self, account: &AccountConfig) -> Option<String> {
        self.read(&account.id, &entry(account))
    }
    fn set(&self, account: &AccountConfig, password: &str) -> Result<(), String> {
        self.write(&entry(account), password)
    }
    // Only as the account is removed (`Job::Remove`): none of its old names is read again.
    fn delete(&self, account: &AccountConfig) {
        self.forget(&account.id, &entry(account), true);
    }
    fn get_smtp(&self, account: &AccountConfig) -> Option<String> {
        self.read(&account.id, &smtp_entry(account))
    }
    fn set_smtp(&self, account: &AccountConfig, password: &str) -> Result<(), String> {
        self.write(&smtp_entry(account), password)
    }
    fn delete_smtp(&self, account: &AccountConfig) {
        self.forget(&account.id, &smtp_entry(account), false);
    }
    // Another secret of the account's (`smime`: its S/MIME certificate's private key).
    fn get_secret(&self, account: &AccountConfig, what: &str) -> Option<String> {
        self.read(&account.id, &secret_entry(account, what))
    }
    fn set_secret(&self, account: &AccountConfig, what: &str, secret: &str) -> Result<(), String> {
        self.write(&secret_entry(account, what), secret)
    }
    fn delete_secret(&self, account: &AccountConfig, what: &str) {
        self.forget(&account.id, &secret_entry(account, what), false);
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;
    use crate::secrets::one_at_a_time;

    /// Removes a keychain test's entries when it ends, failed or not.
    struct Cleanup<F: FnMut()>(F);

    impl<F: FnMut()> Drop for Cleanup<F> {
        fn drop(&mut self) {
            (self.0)()
        }
    }

    /// The entries of keychain test runs that were stopped before they could remove them (`test-`
    /// and a process id no longer running). 226 of them once filled Credential Manager until
    /// Windows refused any more (error 8), and every run after failed.
    fn remove_stopped_runs_entries() {
        use std::process::Command;
        let Ok(list) = Command::new("cmdkey").arg("/list").output() else { return };
        let suffix = format!(".{SERVICE}");
        for line in String::from_utf8_lossy(&list.stdout).lines() {
            let Some((_, target)) = line.split_once("target=") else { continue };
            let target = target.trim();
            let pid = target.strip_prefix("test-").and_then(|r| r.split('|').next()).and_then(|p| p.parse::<u32>().ok());
            let Some(pid) = pid.filter(|&p| p != std::process::id()) else { continue };
            // When tasklist can't say, the run is taken as still going: never another's entries.
            let stopped = Command::new("tasklist")
                .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
                .output()
                .is_ok_and(|o| o.status.success() && !String::from_utf8_lossy(&o.stdout).contains(&format!("\"{pid}\"")));
            if target.ends_with(&suffix) && stopped {
                let _ = Command::new("cmdkey").arg(format!("/delete:{target}")).output();
            }
        }
    }

    /// Issue #5: a Microsoft 365 sign-in (a refresh token of about 2,000 characters, and more
    /// with more claims) couldn't be kept in Windows' Credential Manager. Run here against the
    /// real keychain, under an entry of the test's own that it removes.
    #[test]
    fn a_long_sign_in_is_kept_in_the_keychain() {
        remove_stopped_runs_entries();
        let token: String = (0..2000).map(|i| char::from(b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-_."[i * 7 % 65])).collect();
        let mut a = AccountConfig::guess("keychain-test@contoso.example");
        a.id = format!("test-{}", std::process::id());
        let k = Keychain::for_this_run(format!("test-{}", std::process::id()));
        let _cleanup = Cleanup(|| k.delete(&a));
        let kept = k.set(&a, &token);
        let back = k.get(&a);
        k.delete(&a);
        assert_eq!(kept, Ok(()));
        assert_eq!(back.as_deref(), Some(token.as_str()));
        assert_eq!(k.get(&a), None, "removed with the account");
    }

    /// Trying to break it, on the real keychain: a password kept by an earlier version (UTF-16,
    /// one entry) still reads and is replaced; a secret growing and shrinking leaves no stale
    /// parts; a very long one and one in other scripts come back whole; removing leaves nothing,
    /// not even the parts a write that failed in an earlier version left.
    #[test]
    fn the_keychain_keeps_secrets_growing_shrinking_and_old() {
        remove_stopped_runs_entries();
        let user = format!("test-{}|grow|example", std::process::id());
        let _cleanup = Cleanup(|| secrets::remove(SERVICE, &user));
        let parts_left = || {
            let _turn = one_at_a_time();
            (2..=secrets::MAX_PARTS)
                .filter(|n| keyring::Entry::new(SERVICE, &format!("{user}|part{n}")).is_ok_and(|e| e.get_secret().is_ok()))
                .count()
        };
        // As an earlier Quatrelle kept it.
        {
            let _turn = one_at_a_time();
            keyring::Entry::new(SERVICE, &user).unwrap().set_password("old pässword").unwrap()
        };
        assert_eq!(secrets::load(SERVICE, &user).as_deref(), Some("old pässword"));
        let long = "t".repeat(7000);
        secrets::store(SERVICE, &user, &long).unwrap();
        assert_eq!(secrets::load(SERVICE, &user).as_deref(), Some(long.as_str()));
        assert_eq!(parts_left(), 2, "7000 bytes in three entries");
        secrets::store(SERVICE, &user, "short").unwrap();
        assert_eq!(secrets::load(SERVICE, &user).as_deref(), Some("short"));
        assert_eq!(parts_left(), 0, "the longer one's parts went");
        let huge: String = "密码🔑-".repeat(3000);
        secrets::store(SERVICE, &user, &huge).unwrap();
        assert_eq!(secrets::load(SERVICE, &user).as_deref(), Some(huge.as_str()));
        secrets::remove(SERVICE, &user);
        assert_eq!(secrets::load(SERVICE, &user), None);
        assert_eq!(parts_left(), 0, "every part removed");
        assert!(secrets::store(SERVICE, &user, &"x".repeat(200_000)).is_err(), "too long is refused, not cut");
        assert_eq!(secrets::load(SERVICE, &user), None, "and nothing half-kept");
        assert_eq!(parts_left(), 0, "no parts of the refused one either");
        // Parts with no first part to name them, as a write that failed partway left them in
        // earlier versions (127 of them filled Credential Manager): removing takes them too.
        for n in [2, 9, secrets::MAX_PARTS] {
            let _turn = one_at_a_time();
            keyring::Entry::new(SERVICE, &format!("{user}|part{n}")).unwrap().set_secret(b"orphan").unwrap();
        }
        assert_eq!(parts_left(), 3);
        secrets::remove(SERVICE, &user);
        assert_eq!(parts_left(), 0, "orphaned parts removed");
    }
}
