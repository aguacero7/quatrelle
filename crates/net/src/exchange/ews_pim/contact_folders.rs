// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! The mailbox's other address books: the plain folders of contacts under its Contacts (at any
//! depth), as Outlook lists them under My Contacts. Listed with one `FindFolder` per sync, each
//! read by its changes as the Contacts is ([`read_book`]); Exchange's own kinds of contacts
//! folders (its recipient cache, its suggested contacts…) are left out. And the books made,
//! renamed or deleted here ([`Pim::book_changes`]), done on the server first: `CreateFolder` of
//! a `ContactsFolder` under the Contacts, `UpdateFolder` of its name, `DeleteFolder` into
//! Deleted Items with its contacts. The Contacts itself is never renamed or deleted from here.
//!
//! The server's answers are hostile: so many folders at most, ids and names of bounded length.

use quatrelle_model::pim::{BookChange, plain_name};

use super::changes::{distinguished, read_book};
use super::*;

/// The id an other address book is kept under: `ews:book:<the server's FolderId>`.
pub const BOOK: &str = "ews:book:";

/// The account's other address books read at most: past this, the rest is left out (said in
/// the log).
const MAX_BOOKS: usize = 64;

/// Folders under the Contacts asked for at most (Exchange keeps a few of its own there).
const LISTED: usize = 4 * MAX_BOOKS;

/// The longest name kept, in characters, and the longest folder id, in bytes.
const NAME_CHARS: usize = 120;
const MAX_FOLDER_ID: usize = 512;

/// The plain kind of contacts folder: the others (`IPF.Contact.RecipientCache`…) are Exchange's
/// own.
const PLAIN: &str = "IPF.Contact";

/// The folder of one of the account's other address books (`ews:book:<id>`).
pub fn book_folder(book: &str) -> Option<&str> {
    book.strip_prefix(BOOK).filter(|id| !id.is_empty())
}

/// The folder a contact of address book `book` is made in, and the book it's then in: one of
/// the account's other books, else its Contacts (as every contact went there before those were
/// read).
pub(super) fn folder_of(book: &str) -> (String, &str) {
    match book_folder(book) {
        Some(id) => (format!("<t:FolderId Id=\"{}\"/>", esc(id)), book),
        None => (distinguished("contacts"), CONTACTS),
    }
}

/// The plain folders of contacts under the account's Contacts, at most [`MAX_BOOKS`]: their ids
/// and names.
fn list(c: &Client) -> Result<Vec<(String, String)>> {
    let m = c.call_one(&format!(
        "<m:FindFolder Traversal=\"Deep\"><m:FolderShape><t:BaseShape>IdOnly</t:BaseShape><t:AdditionalProperties>\
         <t:FieldURI FieldURI=\"folder:DisplayName\"/><t:FieldURI FieldURI=\"folder:FolderClass\"/></t:AdditionalProperties></m:FolderShape>\
         <m:IndexedPageFolderView MaxEntriesReturned=\"{LISTED}\" Offset=\"0\" BasePoint=\"Beginning\"/>\
         <m:ParentFolderIds><t:DistinguishedFolderId Id=\"contacts\"/></m:ParentFolderIds></m:FindFolder>"
    ))?;
    Ok(contact_folders_listed(&m))
}

/// The plain folders of contacts a `FindFolder` answer lists (`m`, its response message), at
/// most [`MAX_BOOKS`], each id and name of bounded length: their ids and names. The fuzz target
/// reads answers so.
pub fn contact_folders_listed(m: &El) -> Vec<(String, String)> {
    plain_folders_listed(m, PLAIN, MAX_BOOKS, "Contacts")
}

/// The folders of class `class` (that class alone: not Exchange's own kinds of it) a
/// `FindFolder` answer lists, at most `max` of the first `4 × max` it gives, each id of at most
/// [`MAX_FOLDER_ID`] bytes and name of at most [`NAME_CHARS`] characters (`unnamed` for one
/// without a name): their ids and names.
pub(super) fn plain_folders_listed(m: &El, class: &str, max: usize, unnamed: &str) -> Vec<(String, String)> {
    let found = m.child("RootFolder").and_then(|r| r.child("Folders")).map(|f| f.kids.as_slice()).unwrap_or_default();
    let mut out = Vec::new();
    let mut more = 0usize;
    for f in found.iter().take(max.saturating_mul(4)) {
        if f.text_of("FolderClass").unwrap_or("").trim() != class {
            continue;
        }
        let Some(id) = f.child("FolderId").and_then(|i| i.attr("Id")).filter(|id| !id.is_empty() && id.len() <= MAX_FOLDER_ID) else { continue };
        if out.len() >= max {
            more += 1;
            continue;
        }
        let name: String = plain_name(f.text_of("DisplayName").unwrap_or("")).chars().take(NAME_CHARS).collect();
        out.push((id.to_string(), if name.is_empty() { unnamed.into() } else { name }));
    }
    if more > 0 {
        log::info!("{} {class} folders: the first {max} read, {more} left out", max + more);
    }
    out
}

/// The account's other address books into `books` (their entries) and `out` (their contacts),
/// each read by its changes. A listing that fails keeps them as they were (none goes for it);
/// one the server refuses to read is listed as it was. Only what stops the whole sync (the
/// sign-in refused) is returned.
pub(super) fn read_all(c: &Client, pim: &Pim, books: &mut Vec<BookInfo>, out: &mut DavSync) -> Result<()> {
    let kept_as_were = |books: &mut Vec<BookInfo>, out: &mut DavSync| {
        for b in pim.books.iter().filter(|b| book_folder(&b.id).is_some()) {
            books.push(b.clone());
            out.unchanged_books.push(b.id.clone());
        }
    };
    let listed = match list(c) {
        Ok(l) => l,
        Err(e) if e.is_fatal() => return Err(e),
        Err(e) => {
            log::info!("the account's other address books weren't listed ({e}): kept as they were");
            kept_as_were(books, out);
            return Ok(());
        }
    };
    for (folder_id, name) in listed {
        let id = format!("{BOOK}{folder_id}");
        let folder = format!("<t:FolderId Id=\"{}\"/>", esc(&folder_id));
        match read_book(c, pim, &folder, &id, "one of the account's other address books", &[], out) {
            Ok(state) => books.push(BookInfo { id, name, read_only: false, ctag: state }),
            Err(e) if e.is_fatal() => return Err(e),
            Err(e) => {
                log::info!("one of the account's other address books wasn't read: {e}");
                let ctag = pim.books.iter().find(|b| b.id == id).map(|b| b.ctag.clone()).unwrap_or_default();
                out.unchanged_books.push(id.clone());
                books.push(BookInfo { id, name, read_only: false, ctag });
            }
        }
    }
    Ok(())
}

/// A folder made (`body`, a `CreateFolder`): one of that name there already — made by a sync
/// that didn't get to say so, or in Outlook meanwhile — is as good as made.
pub(super) fn create_folder(c: &Client, body: &str) -> Result<()> {
    let doc = c.call(body)?;
    let m = crate::ews::messages(&doc).first().map(|m| (*m).clone()).ok_or_else(|| NetError::Protocol("an empty answer".into()))?;
    if m.attr("ResponseClass") == Some("Error") && m.text_of("ResponseCode").map(str::trim) == Some("ErrorFolderExists") {
        return Ok(());
    }
    crate::ews::check_message(&m)
}

/// A folder (`id`) deleted into Deleted Items with what it holds, as Outlook deletes one —
/// unless it holds other folders, which would go with it without having been named: refused,
/// with their names. Gone already: done.
pub(super) fn delete_folder(c: &Client, id: &str) -> Result<()> {
    let inside = c.call_one(&format!(
        "<m:FindFolder Traversal=\"Shallow\"><m:FolderShape><t:BaseShape>IdOnly</t:BaseShape><t:AdditionalProperties>\
         <t:FieldURI FieldURI=\"folder:DisplayName\"/></t:AdditionalProperties></m:FolderShape>\
         <m:IndexedPageFolderView MaxEntriesReturned=\"4\" Offset=\"0\" BasePoint=\"Beginning\"/>\
         <m:ParentFolderIds><t:FolderId Id=\"{}\"/></m:ParentFolderIds></m:FindFolder>",
        esc(id)
    ));
    match inside {
        Ok(m) => {
            let root = m.child("RootFolder");
            let found = root.and_then(|r| r.child("Folders")).map(|f| f.kids.as_slice()).unwrap_or_default();
            let total = root.and_then(|r| r.attr("TotalItemsInView")).and_then(|t| t.trim().parse::<usize>().ok()).unwrap_or(0).max(found.len());
            if total > 0 {
                let names: Vec<String> =
                    found.iter().take(3).map(|f| plain_name(f.text_of("DisplayName").unwrap_or("")).chars().take(NAME_CHARS).collect()).collect();
                let more = if total > names.len() { ", …" } else { "" };
                return Err(NetError::No(format!(
                    "not deleted, as the folders inside it ({}{more}) would go with it: delete those first, or delete it in Outlook",
                    names.join(", ")
                )));
            }
        }
        Err(e) if crate::gone(&e) => return Ok(()),
        Err(e) => return Err(e),
    }
    match c.call_one(&format!(
        "<m:DeleteFolder DeleteType=\"MoveToDeletedItems\"><m:FolderIds><t:FolderId Id=\"{}\"/></m:FolderIds></m:DeleteFolder>",
        esc(id)
    )) {
        Err(e) if crate::gone(&e) => Ok(()),
        r => r.map(drop),
    }
}

/// The changes to address books made here, done on the server: those done, or that it refused
/// for good (said in the errors), noted in `out`; one it couldn't be asked about waits for the
/// next sync. Only what stops the whole sync is returned.
pub(super) fn apply_changes(c: &Client, pim: &Pim, out: &mut DavSync) -> Result<()> {
    for change in &pim.book_changes {
        let asked = match change {
            BookChange::Create { name } => create_folder(
                c,
                &format!(
                    "<m:CreateFolder><m:ParentFolderId><t:DistinguishedFolderId Id=\"contacts\"/></m:ParentFolderId><m:Folders><t:ContactsFolder>\
                     <t:FolderClass>{PLAIN}</t:FolderClass><t:DisplayName>{}</t:DisplayName></t:ContactsFolder></m:Folders></m:CreateFolder>",
                    esc(&plain_name(name))
                ),
            ),
            BookChange::Rename { book, name } => match book_folder(book) {
                Some(id) => c
                    .call_one(&format!(
                        "<m:UpdateFolder><m:FolderChanges><t:FolderChange><t:FolderId Id=\"{}\"/><t:Updates><t:SetFolderField>\
                         <t:FieldURI FieldURI=\"folder:DisplayName\"/><t:ContactsFolder><t:DisplayName>{}</t:DisplayName></t:ContactsFolder>\
                         </t:SetFolderField></t:Updates></t:FolderChange></m:FolderChanges></m:UpdateFolder>",
                        esc(id),
                        esc(&plain_name(name))
                    ))
                    .map(drop),
                None => Err(NetError::No("only the account's other address books are changed from here".into())),
            },
            // Into Deleted Items with its contacts, as Outlook deletes one (never with other
            // books inside it).
            BookChange::Delete { book } => match book_folder(book) {
                Some(id) => delete_folder(c, id),
                None => Err(NetError::No("only the account's other address books are changed from here".into())),
            },
        };
        match asked {
            Ok(()) => out.book_changes_done.push(change.clone()),
            Err(e) if e.is_fatal() => return Err(e),
            Err(e @ NetError::No(_)) => {
                out.errors.push(format!("address books: {e}"));
                out.book_changes_refused.push(change.clone());
            }
            Err(e) => out.errors.push(format!("address books: {e}")),
        }
    }
    Ok(())
}
