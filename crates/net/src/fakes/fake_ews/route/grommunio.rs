// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! The fake EWS server answering as a grommunio server was seen to (its EWS answers, observed
//! from outside), where that isn't Exchange's way: each switch off is Exchange's answer, on is
//! grommunio's, so both are tried.

/// What the fake does as grommunio rather than as Exchange.
#[derive(Clone, Debug, Default)]
pub struct Grommunio {
    /// A `FindItem`'s `QueryString` is ignored: every item of the folders asked comes back.
    pub ignores_words: bool,
    /// A `Contains` on `item:Body` is refused (`ErrorInvalidRestriction`, the whole request).
    pub refuses_body_contains: bool,
}

impl Grommunio {
    /// Every switch on: the fake answers as grommunio does wherever it was seen to differ.
    pub fn all() -> Grommunio {
        Grommunio { ignores_words: true, refuses_body_contains: true }
    }
}
