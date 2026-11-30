// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! The fake EWS server's `FindItem` on mail folders: the messages a folder lists, a page at a time,
//! narrowed by a query (`QueryString`) or the restrictions Exchange knows.

use super::*;

impl Data {
    /// `FindItem` in mail folders: its response messages.
    pub(super) fn find_items(&mut self, op: &El) -> Vec<String> {
        let ok = |inner: String| format!("<m:R ResponseClass=\"Success\"><m:ResponseCode>NoError</m:ResponseCode>{inner}</m:R>");
        let err =
            |code: &str| format!("<m:R ResponseClass=\"Error\"><m:MessageText>{code}</m:MessageText><m:ResponseCode>{code}</m:ResponseCode></m:R>");
        let mut out = Vec::new();
        // A folder the mailbox hasn't (a Notes folder, say): as Exchange answers.
        let wanted_folders: Vec<String> =
            op.child("ParentFolderIds").map(|p| p.kids.iter().filter_map(|f| self.folder_id(f)).collect()).unwrap_or_default();
        if wanted_folders.is_empty() {
            out.push(err("ErrorFolderNotFound"));
            return out;
        }
        if wanted_folders.iter().any(|f| self.unrouted(f)) {
            out.push(err("ErrorFolderNotFound"));
            return out;
        }
        let view = op.child("IndexedPageItemView");
        let max: usize = view.and_then(|v| v.attr("MaxEntriesReturned")).and_then(|o| o.parse().ok()).unwrap_or(1000);
        // Pages by offset, as Exchange does (up to 1000 at a time).
        let offset: usize = view.and_then(|v| v.attr("Offset")).and_then(|o| o.parse().ok()).unwrap_or(0);
        let max = max.min(1000);
        if self.found_in.len() < 100_000 {
            self.found_in.extend(wanted_folders.iter().map(|f| (f.clone(), offset, max)));
        }
        let mut list: Vec<&It> = self.items.iter().filter(|i| wanted_folders.contains(&i.folder)).collect();
        // A query: Exchange's own index (AQS words), over subjects, addresses and bodies.
        if let Some(q) = op.child("QueryString") {
            list.retain(|i| crate::fakes::fake_graph::words_match(&q.text, &i.raw));
        }
        // A restriction the server knows: a message found by its `Message-ID`, or the
        // read and flag state.
        if let Some(restriction) = op.find("Restriction") {
            if fields::restriction_refused(restriction) {
                out.push(err("ErrorInvalidRequest"));
                return out;
            }
            let uri = restriction.find("FieldURI").and_then(|f| f.attr("FieldURI")).unwrap_or_default();
            let value = restriction.find("Constant").and_then(|c| c.attr("Value")).unwrap_or_default();
            if uri == "message:InternetMessageId" {
                let want = value.trim_matches(['<', '>']).to_ascii_lowercase();
                list.retain(|i| quatrelle_mime::parse(&i.raw).is_some_and(|p| p.message_id.to_ascii_lowercase() == want));
            }
            // Mail received since then (Cached Exchange Mode's mail kept offline); the
            // times are all written alike, so they compare as text.
            let mut from = Vec::new();
            restriction.all("IsGreaterThanOrEqualTo", &mut from);
            if let Some(cond) = from.iter().find(|c| c.find("FieldURI").and_then(|f| f.attr("FieldURI")) == Some("item:DateTimeReceived")) {
                let since = cond.find("Constant").and_then(|c| c.attr("Value")).unwrap_or_default().to_string();
                list.retain(|i| i.received.as_str() >= since.as_str());
            }
            // What may be more than mail, or was replied to all (an `Or` of classes by
            // their start and of last verbs): refused, or the messages it finds.
            if let Some(kinds) = fields::kinds_search(restriction) {
                self.calls.push("FindItem kinds".into());
                if self.kinds_refused {
                    out.push(err("ErrorInvalidRestriction"));
                    return out;
                }
                list.retain(|i| kinds.admits(i));
            }
            // Replied to or forwarded (`PidTagLastVerbExecuted` within a range).
            if let Some((lo, hi)) = fields::verb_range(restriction) {
                list.retain(|i| i.verb.last.as_deref().and_then(|v| v.parse::<i64>().ok()).is_some_and(|v| (lo..=hi).contains(&v)));
                self.calls.push("FindItem replied".into());
            }
            // Those carrying categories.
            if restriction.find("Exists").and_then(|e| e.find("FieldURI")).and_then(|f| f.attr("FieldURI")) == Some("item:Categories") {
                list.retain(|i| !i.categories.is_empty());
                self.calls.push("FindItem categorized".into());
            }
            // And older than that (read on the server, past what's kept).
            if let Some(cond) = restriction.find("IsLessThan")
                && cond.find("FieldURI").and_then(|f| f.attr("FieldURI")) == Some("item:DateTimeReceived")
            {
                let before = cond.find("Constant").and_then(|c| c.attr("Value")).unwrap_or_default().to_string();
                list.retain(|i| i.received.as_str() < before.as_str());
            }
            let mut all = Vec::new();
            restriction.all("IsEqualTo", &mut all);
            for cond in all {
                let value = cond.find("Constant").and_then(|c| c.attr("Value")).unwrap_or("");
                if cond.find("FieldURI").and_then(|f| f.attr("FieldURI")) == Some("message:IsRead") {
                    let want = value == "true";
                    list.retain(|i| i.read == want);
                } else if cond.find("ExtendedFieldURI").and_then(|e| e.attr("PropertyTag")) == Some("0x1090") {
                    // `PidTagFlagStatus`: 1 complete, 2 flagged.
                    let negated = restriction.find("Not").is_some();
                    if value == "1" {
                        list.retain(|i| i.complete != negated);
                        self.calls.push("FindItem completed".into());
                    } else {
                        list.retain(|i| i.flagged != negated);
                        self.calls.push("FindItem followUps".into());
                    }
                }
            }
        }
        list.sort_by(|a, b| b.received.cmp(&a.received));
        // With the headers asked for (a search): the fields a list shows, and the folder
        // each message is in.
        let mut uris = Vec::new();
        op.all("FieldURI", &mut uris);
        let asked = |u: &str| uris.iter().any(|f| f.attr("FieldURI") == Some(u));
        let with_fields = asked("item:Subject");
        let with_parent = asked("item:ParentFolderId");
        let kind_asked = fields::kind_asked(op);
        let last = offset + max >= list.len();
        let items: String = list
            .iter()
            .skip(offset)
            .take(max)
            .map(|i| {
                if with_fields {
                    let mut x = fields::with_kind(self.item_xml(i, false, false), i, op, false);
                    if with_parent {
                        x = x.replace("</t:Message>", &format!("<t:ParentFolderId Id=\"{}\"/></t:Message>", i.folder));
                    }
                    return x;
                }
                format!(
                    "<t:Message><t:ItemId Id=\"{}\" ChangeKey=\"ck\"/><t:IsRead>{}</t:IsRead>{}{}{}</t:Message>",
                    i.id,
                    i.read,
                    flag_xml(i.flagged, i.complete, i.complete_time.as_deref(), &i.verb, &i.follow_up),
                    categories_xml(&i.categories),
                    fields::kind_xml(i, kind_asked.0, kind_asked.1)
                )
            })
            .collect();
        out.push(ok(format!(
            "<m:RootFolder TotalItemsInView=\"{}\" IncludesLastItemInRange=\"{last}\"><t:Items>{items}</t:Items></m:RootFolder>",
            list.len()
        )));
        out
    }
}
