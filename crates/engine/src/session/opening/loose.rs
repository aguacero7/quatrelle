// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Messages read apart from the folders, each in a window of its own as Outlook opens them: an
//! email attached to another (a double-click on it) or a message file opened with Quatrelle.
//! Read only: answered, forwarded, saved whole, their files opened or saved; nothing of them is
//! kept once their window closes.
//!
//! What's hostile: the message itself (a stranger's). It's parsed as any mail is; its pictures on
//! the web load only once asked for, never when it came in an encrypted message (EFAIL); a file
//! of it handed to another app is never one that runs code; answered, the message it came in isn't
//! marked answered.

use super::*;
use serde_json::json;

/// The most messages open apart at once: the oldest closes for another.
pub const MAX_LOOSE: usize = 8;

/// A message read apart from the folders.
#[derive(Clone, Debug)]
pub struct Loose {
    /// The key it's shown under, made here (never one a sender or a server chooses): see
    /// [`attached_key`]; a message file's is numbered as it opens.
    pub key: MessageKey,
    pub parsed: Arc<mime::Parsed>,
    /// Its source, as it came.
    pub raw: Arc<[u8]>,
    /// The message it came in was encrypted: nothing of it loads from the web, and its answer is
    /// encrypted too where the account can.
    pub encrypted: bool,
    /// How that message came signed or encrypted.
    pub came_as: Option<Scheme>,
    /// The message it came in, if one (a file has none): its account answers it.
    pub outer: Option<MessageKey>,
}

/// The key the email attached to message `outer` as its file `index` is shown under: its own, so
/// what's drawn of it (its pictures) isn't taken for that message's.
pub fn attached_key(outer: &MessageKey, index: usize) -> MessageKey {
    MessageKey { folder: format!("{}\u{1f}attached-{index}", outer.folder), ..outer.clone() }
}

impl Session {
    /// The message open apart under `key`.
    pub fn loose(&self, key: &MessageKey) -> Option<&Loose> {
        self.loose.iter().find(|l| &l.key == key)
    }

    /// The source of a message open apart, which its pictures sent with it are taken out of.
    pub(crate) fn loose_raw(&self, key: &MessageKey) -> Option<Arc<[u8]>> {
        self.loose(key).map(|l| l.raw.clone())
    }

    /// `l` kept while its window is open; past [`MAX_LOOSE`], the oldest is let go.
    fn keep_loose(&mut self, l: Loose) -> MessageKey {
        let key = l.key.clone();
        if self.loose(&key).is_none() {
            if self.loose.len() >= MAX_LOOSE {
                self.loose.remove(0);
            }
            self.loose.push(l);
        }
        key
    }

    /// Open the email attached as file `index` to the message read, or to the message open apart
    /// under `from`: its key, and its subject.
    pub(crate) fn open_attached(&mut self, from: Option<&MessageKey>, index: usize) -> CmdResult {
        let (raw, outer_key, files, encrypted, came_as, outer) = match from {
            Some(k) => {
                let l = self.loose(k).ok_or_else(|| CmdError::Params("that message isn't open".into()))?;
                (l.raw.to_vec(), l.key.clone(), l.parsed.attachments.clone(), l.encrypted, l.came_as, l.outer.clone())
            }
            None => {
                self.whole_here()?;
                let r = self.reading.as_ref().ok_or_else(|| CmdError::Disabled("open a message first".into()))?;
                let files = r.parsed.as_ref().map(|p| p.attachments.clone()).unwrap_or_default();
                // A signed or encrypted message's attachments are the ones inside it.
                let raw = self.readable_raw(&r.key).ok_or_else(|| CmdError::Failed(crate::NOT_DOWNLOADED.into()))?;
                let sec = r.security.as_ref();
                let came_as = sec.filter(|s| s.lock.is_some() || s.signed.is_some()).map(|s| if s.pgp { Scheme::Pgp } else { Scheme::Smime });
                (raw, r.key.clone(), files, sec.is_some_and(|s| s.lock.is_some()), came_as, Some(r.key.clone()))
            }
        };
        let file = files.iter().find(|a| a.index == index).ok_or_else(|| CmdError::Params(format!("no attachment {index}")))?;
        if mime::text_preview_kind(&file.mime, &file.name) != Some("message") {
            return Err(CmdError::Params(format!("{} isn't an email", file.name)));
        }
        let key = attached_key(&outer_key, index);
        if let Some(l) = self.loose(&key) {
            return Ok(json!({"key": key.to_id(), "subject": l.parsed.subject}));
        }
        let data = mime::attachment_data(&raw, index).ok_or_else(|| CmdError::Params(format!("no attachment {index}")))?;
        let parsed = mime::parse(&data).ok_or_else(|| CmdError::Failed(format!("{} can't be read as a message", file.name)))?;
        let subject = parsed.subject.clone();
        self.keep_loose(Loose { key: key.clone(), parsed: Arc::new(parsed), raw: data.into(), encrypted, came_as, outer });
        Ok(json!({"key": key.to_id(), "subject": subject}))
    }

    /// A message file opened (`parsed`, from `raw`), kept apart for its window: its key.
    pub(crate) fn open_message_file(&mut self, raw: &[u8], parsed: mime::Parsed) -> MessageKey {
        self.loose_files = self.loose_files.wrapping_add(1);
        let n = self.loose_files;
        // No account's: none is called that.
        let key = MessageKey { account: "\u{1f}file".into(), folder: format!("\u{1f}file-{n}"), validity: 0, uid: n };
        self.keep_loose(Loose { key, parsed: Arc::new(parsed), raw: raw.into(), encrypted: false, came_as: None, outer: None })
    }

    /// Answer (or forward) the message open apart under `key`, in a window of its own: from the
    /// account of the message it came in, or the one on screen for a file.
    pub(crate) fn answer_loose(&mut self, key: &MessageKey, mode: ReplyMode) -> CmdResult {
        let l = self.loose(key).cloned().ok_or_else(|| CmdError::Params("that message isn't open".into()))?;
        let account = match &l.outer {
            Some(k) => k.account.clone(),
            None => self.current_account().map(|a| a.config.id.clone()).ok_or_else(|| CmdError::Disabled("add an account first".into()))?,
        };
        let answered = Answered {
            key: l.key,
            parsed: l.parsed,
            raw: Some(l.raw.to_vec()),
            came_as: l.came_as,
            encrypted: l.encrypted,
            account,
            folder: l.outer,
            source: None,
            text_first: false,
            window: true,
        };
        self.answer(answered, mode)
    }

    /// The file `index` of the message open apart under `key`.
    pub(crate) fn loose_attachment(&self, key: &MessageKey, index: usize) -> Result<Vec<u8>, CmdError> {
        let l = self.loose(key).ok_or_else(|| CmdError::Params("that message isn't open".into()))?;
        mime::attachment_data(&l.raw, index).ok_or_else(|| CmdError::Params(format!("no attachment {index}")))
    }

    /// Load the web pictures of the message open apart under `key`, asked for: how many.
    pub(crate) fn show_loose_pictures(&mut self, key: &MessageKey) -> Result<usize, CmdError> {
        let l = self.loose(key).cloned().ok_or_else(|| CmdError::Params("that message isn't open".into()))?;
        Ok(self.show_pictures_of(&l.parsed, l.encrypted))
    }

    /// Let go of the message open apart under `key` (its window closed).
    pub(crate) fn close_loose(&mut self, key: &MessageKey) {
        self.loose.retain(|l| &l.key != key);
    }
}
