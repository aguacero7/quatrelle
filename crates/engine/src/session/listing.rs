// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! The message list: what it shows, its filters, how it's arranged, and its rows.

use super::*;
use quatrelle_model::{ListIcon, MessageKind};

mod mentions;
mod previews;
pub use previews::{PreviewWork, PreviewsRead};

/// What the message list shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum View {
    /// Nothing yet (no accounts).
    Empty,
    Folder {
        account: String,
        folder: String,
    },
    /// The same folder of every account (Favorites › All Inboxes).
    Unified {
        role: FolderRole,
    },
    /// Messages waiting to be sent, from every account.
    Outbox,
}

/// The pseudo-folder of Outbox message keys (NUL never appears in a server's folder names).
pub const OUTBOX: &str = "\u{0}outbox";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ListFilter {
    #[default]
    All,
    Unread,
    Flagged,
    /// Mentioning the account's own address (`@…`).
    Mentioned,
    Attachments,
    /// Carrying a category.
    Categorized,
    /// Marked high importance by the sender.
    Important,
    /// Sent to the account's address, or copied to it.
    ToMe,
}

impl ListFilter {
    /// The filters shown as tabs above the list.
    pub const ALL: [ListFilter; 5] = [ListFilter::All, ListFilter::Unread, ListFilter::Flagged, ListFilter::Mentioned, ListFilter::Attachments];
    /// Every filter (the Home tab's Filter menu).
    pub const EVERY: [ListFilter; 8] = [
        ListFilter::All,
        ListFilter::Unread,
        ListFilter::Flagged,
        ListFilter::Mentioned,
        ListFilter::Attachments,
        ListFilter::Categorized,
        ListFilter::Important,
        ListFilter::ToMe,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ListFilter::All => "All",
            ListFilter::Unread => "Unread",
            ListFilter::Flagged => "Flagged",
            ListFilter::Mentioned => "Mentioned",
            ListFilter::Attachments => "Has files",
            ListFilter::Categorized => "Categorized",
            ListFilter::Important => "Important",
            ListFilter::ToMe => "To or Cc me",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            ListFilter::All => "all",
            ListFilter::Unread => "unread",
            ListFilter::Flagged => "flagged",
            ListFilter::Mentioned => "mentioned",
            ListFilter::Attachments => "attachments",
            ListFilter::Categorized => "categorized",
            ListFilter::Important => "important",
            ListFilter::ToMe => "toMe",
        }
    }
}

/// What the message list is sorted and grouped by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Arrange {
    /// Newest first, under Today, Yesterday… (conversations, when on, apply here).
    #[default]
    Date,
    /// By sender, A to Z.
    From,
    /// By the first recipient, A to Z.
    To,
    /// By the categories it carries (their names, in the order the user keeps them), A to Z;
    /// those without one first.
    Categories,
    /// Flagged first.
    Flag,
    /// Largest first, under size ranges.
    Size,
    /// By subject (without Re:, Fwd:…), A to Z.
    Subject,
    /// By what it is: mail first, then meetings, automatic replies, delivery reports, read
    /// receipts and recalls ([`type_rank`]).
    Type,
    /// With attachments first.
    Attachments,
    /// By the account it's in (its address), A to Z: a list of several accounts' mail (All
    /// Inboxes, a search of every account).
    Account,
    /// High importance first, then normal, then low.
    Importance,
}

impl Arrange {
    /// In the order the View tab's gallery shows them.
    pub const ALL: [Arrange; 11] = [
        Arrange::Date,
        Arrange::From,
        Arrange::To,
        Arrange::Categories,
        Arrange::Flag,
        Arrange::Size,
        Arrange::Subject,
        Arrange::Type,
        Arrange::Attachments,
        Arrange::Account,
        Arrange::Importance,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Arrange::Date => "date",
            Arrange::From => "from",
            Arrange::To => "to",
            Arrange::Categories => "categories",
            Arrange::Flag => "flag",
            Arrange::Size => "size",
            Arrange::Subject => "subject",
            Arrange::Type => "type",
            Arrange::Attachments => "attachments",
            Arrange::Account => "account",
            Arrange::Importance => "importance",
        }
    }

    pub fn from_code(s: &str) -> Option<Arrange> {
        Arrange::ALL.into_iter().find(|a| a.code() == s)
    }

    /// The name shown in the View tab and above the list.
    pub fn label(self) -> &'static str {
        match self {
            Arrange::Date => "Date",
            Arrange::From => "From",
            Arrange::To => "To",
            Arrange::Categories => "Categories",
            Arrange::Flag => "Flag status",
            Arrange::Size => "Size",
            Arrange::Subject => "Subject",
            Arrange::Type => "Type",
            Arrange::Attachments => "Attachments",
            Arrange::Account => "Account",
            Arrange::Importance => "Importance",
        }
    }
}

/// What arranging reads of a message beyond the message itself: the names of the categories it
/// carries, its account's name and what kind of message it is, as the session knows them
/// ([`Session`]'s), or, in the tests, as the message alone says (`Plain`).
pub(crate) trait ArrangeKeys {
    /// Its categories' names, in the order the user keeps them, with ", " between (empty: none).
    fn category_names(&self, m: &Summary) -> String;
    /// Its account's name.
    fn account_name(&self, m: &Summary) -> String;
    /// What kind of message it is.
    fn kind_known(&self, m: &Summary) -> MessageKind;
}

/// Arranging by what a message says of itself alone: no categories known, its account by its id,
/// its kind as kept.
#[cfg(test)]
pub(crate) struct Plain;

#[cfg(test)]
impl ArrangeKeys for Plain {
    fn category_names(&self, _: &Summary) -> String {
        String::new()
    }

    fn account_name(&self, m: &Summary) -> String {
        m.key.account.clone()
    }

    fn kind_known(&self, m: &Summary) -> MessageKind {
        m.kind
    }
}

impl ArrangeKeys for Session {
    fn category_names(&self, m: &Summary) -> String {
        // Most messages carry no keyword at all: nothing to look for.
        if m.flags.keywords.is_empty() {
            return String::new();
        }
        self.categories_of(m).iter().map(|c| c.name.trim()).collect::<Vec<_>>().join(", ")
    }

    fn account_name(&self, m: &Summary) -> String {
        self.account(&m.key.account).map(|a| a.config.email.trim()).filter(|e| !e.is_empty()).unwrap_or(&m.key.account).to_string()
    }

    fn kind_known(&self, m: &Summary) -> MessageKind {
        self.kind_of(m)
    }
}

/// Who a message is shown under: a name, else the address, else nothing.
pub(super) fn person(a: Option<&quatrelle_model::EmailAddress>) -> String {
    a.map(|a| if a.name.trim().is_empty() { a.email.trim().to_string() } else { a.name.trim().to_string() }).unwrap_or_default()
}

/// The fixed headings an arranged list shows (for translations).
pub const ARRANGE_HEADINGS: [&str; 24] = [
    "Under 10 KB",
    "10 to 25 KB",
    "25 to 100 KB",
    "100 to 500 KB",
    "500 KB to 1 MB",
    "1 to 5 MB",
    "Over 5 MB",
    "Flagged",
    "Completed",
    "Not flagged",
    "With attachments",
    "Without attachments",
    "(no subject)",
    "(nobody)",
    "No category",
    "Mail",
    "Meetings",
    "Automatic replies",
    "Delivery reports",
    "Read receipts",
    "Recalls",
    "High importance",
    "Normal importance",
    "Low importance",
];

/// Where a list arranged by the flag puts a message: flagged first, then those marked complete.
pub(super) fn flag_rank(m: &Summary) -> u8 {
    if m.flags.flagged { 2 } else { u8::from(m.flags.follow_up_complete()) }
}

/// The size range a message is shown under.
pub(super) fn size_group(size: u32) -> &'static str {
    match size {
        0..10_240 => "Under 10 KB",
        10_240..25_600 => "10 to 25 KB",
        25_600..102_400 => "25 to 100 KB",
        102_400..512_000 => "100 to 500 KB",
        512_000..1_048_576 => "500 KB to 1 MB",
        1_048_576..5_242_880 => "1 to 5 MB",
        _ => "Over 5 MB",
    }
}

/// Where a list arranged by type puts a kind of message (smallest first), and the heading it's
/// shown under: mail, meetings, automatic replies, delivery reports, read receipts, recalls.
pub(super) fn type_rank(kind: MessageKind) -> (u8, &'static str) {
    use MessageKind as K;
    match kind {
        K::Unknown | K::Plain => (0, "Mail"),
        K::MeetingRequest | K::MeetingCanceled | K::MeetingAccepted | K::MeetingTentative | K::MeetingDeclined => (1, "Meetings"),
        K::AutoReply => (2, "Automatic replies"),
        K::NotDelivered | K::Delayed | K::Delivered => (3, "Delivery reports"),
        K::ReadReceipt | K::NotRead => (4, "Read receipts"),
        K::Recall | K::RecallDone | K::RecallFailed => (5, "Recalls"),
    }
}

/// The heading a list arranged by importance shows a message under.
pub(super) fn importance_group(importance: i8) -> &'static str {
    match importance.signum() {
        1 => "High importance",
        -1 => "Low importance",
        _ => "Normal importance",
    }
}

/// A message's name in a list arranged by a name (sender, recipient, subject, categories,
/// account), lower-cased: what it's sorted by. None for the other arrangements.
fn name_key<'a>(arrange: Arrange, keys: &'a dyn ArrangeKeys) -> Option<Box<dyn Fn(&Summary) -> String + 'a>> {
    match arrange {
        Arrange::From => Some(Box::new(|m: &Summary| person(Some(&m.from)).to_lowercase())),
        Arrange::To => Some(Box::new(|m: &Summary| person(m.to.first()).to_lowercase())),
        Arrange::Subject => Some(Box::new(|m: &Summary| m.base_subject().to_lowercase())),
        Arrange::Categories => Some(Box::new(move |m: &Summary| keys.category_names(m).to_lowercase())),
        Arrange::Account => Some(Box::new(move |m: &Summary| keys.account_name(m).to_lowercase())),
        _ => None,
    }
}

/// The order of two messages in a list arranged by other than a name, before newest first.
fn by_rank(arrange: Arrange, keys: &dyn ArrangeKeys, a: &Summary, b: &Summary) -> std::cmp::Ordering {
    match arrange {
        Arrange::Size => b.size.cmp(&a.size),
        Arrange::Flag => flag_rank(b).cmp(&flag_rank(a)),
        Arrange::Attachments => b.has_attachments.cmp(&a.has_attachments),
        Arrange::Importance => b.importance.signum().cmp(&a.importance.signum()),
        Arrange::Type => type_rank(keys.kind_known(a)).0.cmp(&type_rank(keys.kind_known(b)).0),
        Arrange::Date | Arrange::From | Arrange::To | Arrange::Subject | Arrange::Categories | Arrange::Account => {
            b.received_at().cmp(&a.received_at())
        }
    }
}

/// Sort a list as `arrange` says (each one's natural order; `reverse` the other way), newest
/// first among equals, by what the messages say of themselves (`Plain`).
#[cfg(test)]
pub(crate) fn arrange_list<M: std::borrow::Borrow<Summary>>(list: &mut [M], arrange: Arrange, reverse: bool) {
    arrange_list_with(list, arrange, reverse, &Plain);
}

/// [`arrange_list`], with what `keys` knows of the messages' categories, accounts and kinds.
pub(crate) fn arrange_list_with<M: std::borrow::Borrow<Summary>>(list: &mut [M], arrange: Arrange, reverse: bool, keys: &dyn ArrangeKeys) {
    let newest = |a: &M, b: &M| {
        let (a, b) = (a.borrow(), b.borrow());
        b.received_at().cmp(&a.received_at()).then_with(|| b.key.cmp(&a.key))
    };
    // By a name: each one's name lower-cased once (it was in every comparison, twice), over
    // the list already newest first, which the sort keeps among equal names.
    if let Some(text) = name_key(arrange, keys) {
        list.sort_by(newest);
        if reverse {
            list.sort_by_cached_key(|m| std::cmp::Reverse(text(m.borrow())));
        } else {
            list.sort_by_cached_key(|m| text(m.borrow()));
        }
        return;
    }
    list.sort_by(|a, b| {
        let primary = by_rank(arrange, keys, a.borrow(), b.borrow());
        let primary = if reverse { primary.reverse() } else { primary };
        primary.then_with(|| newest(a, b))
    });
}

/// The order [`arrange_list_with`] puts a list in, one pair at a time (where a message goes in a
/// list already arranged): by the arrangement's own key (a name lower-cased, reversed or not),
/// then newest first; the same for every pair, so it's the sort's order.
pub(super) fn arranged<'a>(arrange: Arrange, reverse: bool, keys: &'a dyn ArrangeKeys) -> impl Fn(&Summary, &Summary) -> std::cmp::Ordering + 'a {
    let text = name_key(arrange, keys);
    move |a: &Summary, b: &Summary| {
        let newest = || b.received_at().cmp(&a.received_at()).then_with(|| b.key.cmp(&a.key));
        if let Some(text) = &text {
            let o = text(a).cmp(&text(b));
            return if reverse { o.reverse() } else { o }.then_with(newest);
        }
        let primary = by_rank(arrange, keys, a, b);
        if reverse { primary.reverse() } else { primary }.then_with(newest)
    }
}

/// A folder of an account, by path.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FolderRef {
    pub account: String,
    pub folder: String,
}

/// A line in the message list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// A date heading (`Today`, `Last week`…), or another heading of a fixed text.
    Header(&'static str),
    /// A heading that's a name (a sender, a recipient, a subject), shown as it is.
    Group(String),
    /// A message (index into [`Session::list`]); with conversations on, the newest message of a
    /// conversation and how many messages (and unread ones) it holds.
    Message { index: usize, count: usize, unread: usize },
}

/// Previews worked out in one go: a screenful takes a few frames, the window drawn between them
/// (reading a big message's text out takes milliseconds).
const PREVIEW_STEP: usize = 6;
/// The sources read for previews in one go, at most (a bigger one goes alone).
const PREVIEW_STEP_BYTES: usize = 4 << 20;
/// Previews kept in memory (a couple of hundred bytes each); past it they're worked out again.
const PREVIEWS_KEPT: usize = 5_000;
/// A message whose source wasn't here is looked at again after this long (downloading ahead
/// brings it meanwhile).
const PREVIEW_AGAIN_SECS: i64 = 60;

/// The longest source read for the kind it tells; a bigger one is taken as a plain message
/// (as the transports do).
const KIND_SOURCE_MAX: usize = 8 << 20;

/// What a list row's source on this computer gave: its preview, and what kind of message it is.
#[derive(Clone, Debug)]
pub(super) enum Preview {
    /// The preview (empty when the row came with one to keep) and the kind of message.
    Read { text: String, kind: MessageKind },
    /// No source on this computer when looked (at that time).
    Missing(i64),
}

/// Whether a row's list entry has a preview to show as it is: one, and none of its letters
/// replaced (« � »: worked out before text said to be UTF-8 that isn't was read as Windows-1252,
/// « test éàç ����� », or given so by a server), which is worked out again from its source.
fn preview_kept(m: &Summary) -> bool {
    !m.preview.is_empty() && !m.preview.contains('\u{FFFD}')
}

impl Session {
    /// A message's preview in the list: its list entry's, or the one worked out from its source
    /// when it came without one, or with letters replaced ([`Session::fill_previews`]; the
    /// entry's own until then, or while its source isn't here).
    pub fn preview_of<'a>(&'a self, m: &'a Summary) -> &'a str {
        if preview_kept(m) {
            return &m.preview;
        }
        match self.previews.get(&m.key) {
            Some(Preview::Read { text, .. }) => text,
            _ => &m.preview,
        }
    }

    /// Whether a row's preview is still to be worked out from its source.
    pub fn preview_wanted(&self, m: &Summary) -> bool {
        !preview_kept(m) && self.source_wanted(m)
    }

    /// Whether a row's source is still to be read, for its preview or for its kind (a message
    /// kept as it came, with nothing said of what it is): never the Outbox's, nor a row read
    /// already; one whose source wasn't here is looked at again after a minute.
    pub fn source_wanted(&self, m: &Summary) -> bool {
        (!preview_kept(m) || m.kind.is_unknown())
            && m.key.folder != OUTBOX
            && !self.previews_pending.contains(&m.key)
            && match self.previews.get(&m.key) {
                None => true,
                Some(Preview::Read { .. }) => false,
                Some(Preview::Missing(at)) => self.clock.now.saturating_sub(*at) >= PREVIEW_AGAIN_SECS,
            }
    }

    /// What kind of message a row is: the one its list entry has, else the one read from its
    /// source here ([`Session::fill_previews`]), else [`MessageKind::Unknown`].
    pub fn kind_of(&self, m: &Summary) -> MessageKind {
        if !m.kind.is_unknown() {
            return m.kind;
        }
        match self.previews.get(&m.key) {
            Some(Preview::Read { kind, .. }) => *kind,
            _ => MessageKind::Unknown,
        }
    }

    /// The one icon a row shows (`with_smime` as in [`Summary::list_icon`]).
    pub fn list_icon(&self, m: &Summary, with_smime: bool) -> Option<ListIcon> {
        quatrelle_model::list_icon(&m.flags, self.kind_of(m), m.smime, with_smime)
    }

    /// Everything true of a row, by priority (what its icon's tooltip says).
    pub fn list_said(&self, m: &Summary) -> Vec<ListIcon> {
        quatrelle_model::list_said(&m.flags, self.kind_of(m), m.smime)
    }

    /// How many rows' sources were looked at, found or not (what the tests of the cost count).
    #[cfg(test)]
    pub(crate) fn sources_looked_at(&self) -> usize {
        self.previews.len()
    }

    /// [`Session::take_preview_work`], done here and now, for what can't wait (a command, the
    /// tests): whether some of `keys` are left.
    pub fn fill_previews(&mut self, keys: &[MessageKey]) -> bool {
        let Some(work) = self.take_preview_work(keys) else { return false };
        let read = work.run();
        let left = read.left;
        self.finish_previews(read);
        left
    }
}
