// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Copying a folder within an account ([`super::Job::CopyFolder`]): how much one step copies,
//! and how big a copy may be. A copy is the user's own act on their own mailbox, but one click
//! on a folder holding years of mail and hundreds of folders would keep the connection busy for
//! hours: past these it's refused, saying why, before anything is made.

/// The most messages one step copies (`UID COPY` of a set of UIDs): a step is short, so the
/// opened messages and the changes waiting go between two of them.
pub const COPY_BATCH: usize = 500;

/// The most folders one copy makes (the folder and every folder in it).
pub const COPY_MAX_FOLDERS: usize = 200;

/// The deepest a copied folder may be below the one copied.
pub const COPY_MAX_DEPTH: usize = 12;

/// The most messages one copy takes along (as the folders count them, and as the server says
/// at each folder's first step).
pub const COPY_MAX_MESSAGES: u64 = 50_000;
