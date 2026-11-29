// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! Notes, as Outlook's Notes keeps them: text, a colour and a window's size.

use serde::{Deserialize, Serialize};

/// A note, as Outlook's Notes keeps them: text, and a colour.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub uid: String,
    pub text: String,
    /// Outlook's note colours: 0 blue, 1 green, 2 pink, 3 yellow (the usual), 4 white.
    #[serde(default = "yellow")]
    pub color: u8,
    /// When it was last changed (Unix seconds).
    #[serde(default)]
    pub modified: i64,
    /// Its window's size, in pixels, as Outlook keeps it (MS-OXONOTE PidLidNoteWidth and
    /// PidLidNoteHeight); 0: never set, so its window opens at the usual size.
    #[serde(default)]
    pub width: u16,
    #[serde(default)]
    pub height: u16,
}

/// A note's smallest window, and the largest side of one.
pub const NOTE_MIN_WIDTH: u16 = 160;
pub const NOTE_MIN_HEIGHT: u16 = 120;
pub const NOTE_MAX_SIDE: u16 = 4000;

/// A side of a note's window as read from elsewhere (a server, a data file): 0 or less, none
/// set; anything else held to `min` and [`NOTE_MAX_SIDE`].
pub fn note_side(v: i64, min: u16) -> u16 {
    if v <= 0 { 0 } else { u16::try_from(v.min(i64::from(NOTE_MAX_SIDE))).unwrap_or(NOTE_MAX_SIDE).max(min) }
}

fn yellow() -> u8 {
    NOTE_YELLOW
}

/// The colour a new note takes, as in Outlook.
pub const NOTE_YELLOW: u8 = 3;
/// How many note colours there are.
pub const NOTE_COLORS: u8 = 5;

impl Note {
    /// Its first line: what a list of notes shows as its title.
    pub fn title(&self) -> &str {
        self.text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("")
    }

    /// Its window's size (width, height), when one was set.
    pub fn size(&self) -> Option<(u16, u16)> {
        (self.width > 0 && self.height > 0).then_some((self.width, self.height))
    }
}

/// A note with where it lives: `href` is its item on the server (Exchange's Notes folder),
/// empty for a note kept on this computer only.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredNote {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub href: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub etag: String,
    pub note: Note,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dirty: bool,
}
