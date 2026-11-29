// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! EWS: the rule watch's other signals — the automatic replies, the delegates, the Inbox's
//! permissions, hidden folders, and (behind a flag) the Inbox's associated `IPM.Rule.*` items
//! (rules an editor like MFCMAPI can leave hidden from `GetInboxRules`). Each signal is read on
//! its own, so one refused operation doesn't hide the others, and every count is capped.

use super::*;
use quatrelle_model::organize::rulewatch::signals::{Maybe, OofSignal, PermSignal, Signals};

const MAX_DELEGATES: usize = 50;
const MAX_PERMS: usize = 100;
const MAX_HIDDEN: usize = 500;
const MAX_ASSOC: usize = 100;
const PAGE: usize = 100;

/// FNV-1a: stable across builds, and the account document's schema versions it anyway.
fn fnv(text: &str) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in text.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

impl Client {
    /// All the watch's signals in one pass.
    pub fn watch_signals(&self, associated_rules: bool) -> Signals {
        let mut s = Signals::default();
        s.oof = match self.vacation() {
            Ok(v) => Maybe::ok(OofSignal {
                enabled: v.enabled,
                // `outside` empty is Exchange's "All": every outside sender gets a reply.
                outside_all: v.outside.is_empty(),
                external_reply: v.external.is_some(),
                text_hash: fnv(&format!("{}\u{1}{}", v.text, v.external.unwrap_or_default())),
            }),
            Err(e) => Maybe::err(e.to_string()),
        };
        s.delegates = match self.delegate_list() {
            Ok(list) => Maybe::ok(list),
            Err(e) => Maybe::err(e.to_string()),
        };
        s.permissions = match self.inbox_permissions() {
            Ok(list) => Maybe::ok(list),
            Err(e) => Maybe::err(e.to_string()),
        };
        s.hidden_folders = match self.hidden_folders() {
            Ok(list) => Maybe::ok(list),
            Err(e) => Maybe::err(e.to_string()),
        };
        s.associated_rules = if associated_rules {
            match self.associated_rule_items() {
                Ok(list) => Maybe::ok(list),
                Err(e) => Maybe::err(e.to_string()),
            }
        } else {
            Maybe::default() // not asked: no value, no error
        };
        s
    }

    /// `GetDelegate`: the addresses with delegate rights on this mailbox.
    fn delegate_list(&self) -> Result<Vec<String>> {
        let doc = self.call(&format!(
            "<m:GetDelegate><m:Mailbox><t:EmailAddress>{}</t:EmailAddress></t:Mailbox><m:IncludeDelegates>true</m:IncludeDelegates></m:GetDelegate>",
            esc(&self.email)
        ))?;
        let m = operation(&doc, "GetDelegateResponseMessage")?;
        check_message(m)?;
        let mut users = Vec::new();
        doc.all("DelegateUser", &mut users);
        let mut out = Vec::new();
        for u in users {
            let addr = u.find("PrimarySmtpAddress").map(|a| a.text.trim().to_string()).unwrap_or_default();
            if addr.contains('@') && !out.contains(&addr) {
                out.push(addr);
                if out.len() >= MAX_DELEGATES {
                    break;
                }
            }
        }
        Ok(out)
    }

    /// `GetFolder` on the Inbox with all properties: its `PermissionSet`.
    fn inbox_permissions(&self) -> Result<Vec<PermSignal>> {
        let doc = self.call(
            "<m:GetFolder><m:FolderShape><t:BaseShape>AllProperties</t:BaseShape></m:FolderShape>\
             <m:FolderIds><t:DistinguishedFolderId Id=\"inbox\"/></m:FolderIds></m:GetFolder>",
        )?;
        let m = operation(&doc, "GetFolderResponse")?;
        check_message(m)?;
        let mut perms = Vec::new();
        doc.all("Permission", &mut perms);
        let mut out = Vec::new();
        for p in perms {
            let user = p
                .find("UserId")
                .map(|u| u.text_of("SmtpAddress").or_else(|| u.text_of("SpecialRecipient")).unwrap_or("").trim().to_string())
                .unwrap_or_default();
            let level = p.text_of("PermissionLevel").unwrap_or("None").trim().to_string();
            if user.is_empty() || level == "None" {
                continue;
            }
            out.push(PermSignal { folder: "Inbox".into(), user, level });
            if out.len() >= MAX_PERMS {
                break;
            }
        }
        Ok(out)
    }

    /// `FindFolder` deep, with `PR_ATTR_HIDDEN` (0x10F4) asked as an extended property: the
    /// folders the server keeps hidden. Paged, as Exchange answers.
    fn hidden_folders(&self) -> Result<Vec<String>> {
        let mut out: Vec<String> = Vec::new();
        let mut offset = 0usize;
        loop {
            let doc = self.call(&format!(
                "<m:FindFolder Traversal=\"Deep\"><m:FolderShape><t:BaseShape>IdOnly</t:BaseShape><t:AdditionalProperties>\
                 <t:ExtendedFieldURI PropertyTag=\"0x10F4\" PropertyType=\"Boolean\"/></t:AdditionalProperties></m:FolderShape>\
                 <m:IndexedPageFolderView MaxEntriesReturned=\"{PAGE}\" Offset=\"{offset}\"/>\
                 <m:ParentFolderIds><t:DistinguishedFolderId Id=\"msgfolderroot\"/></m:ParentFolderIds></m:FindFolder>"
            ))?;
            let m = operation(&doc, "FindFolderResponse")?;
            check_message(m)?;
            let root = m.find("RootFolder").ok_or_else(|| NetError::Protocol("no RootFolder".into()))?;
            let mut folders = Vec::new();
            root.all("Folder", &mut folders);
            let mut pages = Vec::new();
            root.all("CalendarFolder", &mut pages);
            folders.extend(pages);
            for f in folders {
                let hidden = f.find("ExtendedProperty").and_then(|e| e.find("Value")).is_some_and(|v| v.text.trim() == "true");
                if hidden {
                    let name = f.text_of("DisplayName").unwrap_or("").trim().to_string();
                    if !out.contains(&name) {
                        out.push(name);
                    }
                }
            }
            if out.len() >= MAX_HIDDEN {
                break;
            }
            let last = root.attr("IncludesLastItemInRange") == Some("true");
            let count = root.children("Folders").count();
            if last || count == 0 {
                break;
            }
            offset += count;
            if offset >= MAX_HIDDEN {
                break;
            }
        }
        out.truncate(MAX_HIDDEN);
        Ok(out)
    }

    /// `FindItem Traversal="Associated"` on the Inbox: the items associated with it, which is
    /// where a rule hidden from `GetInboxRules` can sit (`IPM.Rule.*`). Experimental.
    fn associated_rule_items(&self) -> Result<Vec<String>> {
        let mut out: Vec<String> = Vec::new();
        let mut offset = 0usize;
        loop {
            let doc = self.call(&format!(
                "<m:FindItem Traversal=\"Associated\"><m:ItemShape><t:BaseShape>IdOnly</t:BaseShape><t:AdditionalProperties>\
                 <t:FieldURI FieldURI=\"item:ItemClass\"/></t:AdditionalProperties></m:ItemShape>\
                 <m:IndexedPageItemView MaxEntriesReturned=\"{PAGE}\" Offset=\"{offset}\"/>\
                 <m:ParentFolderIds><t:DistinguishedFolderId Id=\"inbox\"/></m:ParentFolderIds></m:FindItem>"
            ))?;
            let m = operation(&doc, "FindItemResponse")?;
            check_message(m)?;
            let root = m.find("RootFolder").ok_or_else(|| NetError::Protocol("no RootFolder".into()))?;
            let mut items = Vec::new();
            root.all("Item", &mut items);
            for it in items {
                let class = it.text_of("ItemClass").unwrap_or("").trim();
                if class.starts_with("IPM.Rule") {
                    let id = it.child("ItemId").and_then(|i| i.attr("Id")).unwrap_or("").to_string();
                    let what = if id.is_empty() { class.to_string() } else { format!("{class} {id}") };
                    if !out.contains(&what) {
                        out.push(what);
                    }
                }
            }
            if out.len() >= MAX_ASSOC {
                break;
            }
            let last = root.attr("IncludesLastItemInRange") == Some("true");
            let count = root.children("Items").count();
            if last || count == 0 {
                break;
            }
            offset += count;
            if offset >= MAX_ASSOC {
                break;
            }
        }
        out.truncate(MAX_ASSOC);
        Ok(out)
    }
}
