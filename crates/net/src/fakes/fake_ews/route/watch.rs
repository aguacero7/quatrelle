// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! The fake EWS server's rule-watch operations: GetDelegate, a GetFolder that asks for the
//! Inbox's permissions, a FindFolder that asks for PR_ATTR_HIDDEN, and the Inbox's associated
//! items. Only the requests the watch makes are answered here; the rest fall through.

use super::*;

impl Data {
    /// A watch operation answered; `None` for any other, which the normal routes answer.
    pub(super) fn watch_route(&mut self, op: &El) -> Option<Vec<String>> {
        let ok = |inner: String| format!("<m:R ResponseClass=\"Success\"><m:ResponseCode>NoError</m:ResponseCode>{inner}</m:R>");
        let err =
            |code: &str| format!("<m:R ResponseClass=\"Error\"><m:MessageText>{code}</m:MessageText><m:ResponseCode>{code}</m:ResponseCode></m:R>");
        let refused = |name: &str| self.refuse_ops.iter().any(|r| r == name);
        let mut out = Vec::new();
        match op.name.as_str() {
            "GetDelegate" => {
                if refused("GetDelegate") {
                    out.push(err("ErrorAccessDenied"));
                    return Some(out);
                }
                let users: String = self
                    .delegates
                    .iter()
                    .map(|a| format!("<m:DelegateUser><t:UserId><t:PrimarySmtpAddress>{}</t:PrimarySmtpAddress></t:UserId></m:DelegateUser>", esc(a)))
                    .collect();
                out.push(ok(format!("<m:Delegates>{users}</m:Delegates>")));
                Some(out)
            }
            // A GetFolder asking for all properties (the watch reads the PermissionSet); the
            // normal IdOnly ones are answered by the folder route.
            "GetFolder" if op.find("BaseShape").is_some_and(|b| b.text.trim() == "AllProperties") => {
                if refused("GetFolder") {
                    out.push(err("ErrorAccessDenied"));
                    return Some(out);
                }
                let perms: String = self
                    .inbox_perms
                    .iter()
                    .map(|(user, level)| {
                        let uid = if user.contains('@') {
                            format!("<t:SmtpAddress>{}</t:SmtpAddress>", esc(user))
                        } else {
                            format!("<t:SpecialRecipient>{}</t:SpecialRecipient>", esc(user))
                        };
                        format!("<t:Permission><t:UserId>{uid}</t:UserId><t:PermissionLevel>{}</t:PermissionLevel></t:Permission>", esc(level))
                    })
                    .collect();
                out.push(ok(format!(
                    "<m:Folders><t:Folder><t:FolderId Id=\"inbox\"/><t:DisplayName>Inbox</t:DisplayName>\
                     <t:PermissionSet>{perms}</t:PermissionSet></t:Folder></m:Folders>"
                )));
                Some(out)
            }
            // A deep FindFolder asking for PR_ATTR_HIDDEN (0x10F4): the hidden folders.
            "FindFolder"
                if op.attr("Traversal") == Some("Deep") && op.find("ExtendedFieldURI").is_some_and(|f| f.attr("PropertyTag") == Some("0x10F4")) =>
            {
                if refused("FindFolder") {
                    out.push(err("ErrorAccessDenied"));
                    return Some(out);
                }
                let folders: String = self
                    .hidden_folders
                    .iter()
                    .map(|n| format!(
                        "<t:Folder><t:FolderId Id=\"h-{}\"/><t:DisplayName>{}</t:DisplayName>\
                         <t:ExtendedProperty><t:ExtendedFieldURI PropertyTag=\"0x10F4\" PropertyType=\"Boolean\"/><t:Value>true</t:Value></t:ExtendedProperty></t:Folder>",
                        esc(n),
                        esc(n)
                    ))
                    .collect();
                out.push(ok(format!("<m:RootFolder IncludesLastItemInRange=\"true\"><t:Folders>{folders}</t:Folders></m:RootFolder>")));
                Some(out)
            }
            // The Inbox's associated items (the watch looks for IPM.Rule.* there).
            "FindItem"
                if op.attr("Traversal") == Some("Associated") && op.find("DistinguishedFolderId").is_some_and(|f| f.attr("Id") == Some("inbox")) =>
            {
                if refused("FindItem") {
                    out.push(err("ErrorAccessDenied"));
                    return Some(out);
                }
                let items: String = self
                    .associated
                    .iter()
                    .map(|a| format!("<t:Item><t:ItemId Id=\"{}\"/><t:ItemClass>IPM.Rule.Message</t:ItemClass></t:Item>", esc(a)))
                    .collect();
                out.push(ok(format!("<m:RootFolder IncludesLastItemInRange=\"true\"><t:Items>{items}</t:Items></m:RootFolder>")));
                Some(out)
            }
            _ => None,
        }
    }
}
