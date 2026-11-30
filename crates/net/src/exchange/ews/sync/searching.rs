// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! EWS: the server searched — the words of a query as Exchange's own (`QueryString`), the folders
//! of a search box asked at once, and one folder's messages found to come into its list.

use super::*;

/// The query in Exchange's own syntax (`QueryString`, its Advanced Query Syntax): the words, and
/// the fields Quatrelle's queries name that Exchange knows too. A clause it has no word for
/// (`is:unread`, `keyword:…`) is left to the local index rather than sent as nonsense.
pub(crate) fn aqs_of(query: &str) -> String {
    use quatrelle_model::search::{Field, Query as ModelQuery, Term};
    let q = ModelQuery::parse(query);
    let mut out: Vec<String> = Vec::new();
    for c in q.clauses.iter().filter(|c| !c.negated) {
        let part = match &c.term {
            Term::Words(field, ws) => {
                let prefix = match field {
                    Field::From => "from:",
                    Field::To => "to:",
                    Field::Subject => "subject:",
                    Field::Body => "body:",
                    Field::Any => "",
                };
                ws.iter().map(|w| format!("{prefix}{w}")).collect::<Vec<_>>().join(" ")
            }
            Term::Phrase(field, s) => {
                let s = s.replace('"', " ");
                let prefix = match field {
                    Field::From => "from:",
                    Field::To => "to:",
                    Field::Subject => "subject:",
                    Field::Body => "body:",
                    Field::Any => "",
                };
                format!("{prefix}\"{s}\"")
            }
            _ => continue,
        };
        out.push(part);
    }
    out.join(" ")
}

/// Messages the server finds for `query` in `folders` (paths), as the headers a sync reads:
/// Exchange searches with its own index, bodies included, so a message whose text isn't on this
/// computer is found too — what Outlook does. `limit` bounds the answer (its newest ones).
pub fn search(c: &Client, st: &mut State, account: &str, folders: &[String], query: &str, limit: usize) -> Result<Vec<Summary>> {
    let query = aqs_of(query);
    if query.is_empty() {
        return Ok(Vec::new());
    }
    // The folders this account's state knows, and their ids on the server.
    let mut known: Vec<(String, String)> = Vec::new();
    for path in folders {
        if let Ok(id) = st.mailbox(path) {
            known.push((path.clone(), id.to_string()));
        }
        // A folder list of a mailbox's size (a hundred and ten here) is one small request; a
        // thousand would not be.
        if known.len() >= 250 {
            break;
        }
    }
    if known.is_empty() {
        return Ok(Vec::new());
    }
    let ids: String = known.iter().map(|(_, id)| format!("<t:FolderId Id=\"{}\"/>", esc(id))).collect();
    let m = c.call_one(&format!(
        "<m:FindItem Traversal=\"Shallow\"><m:ItemShape><t:BaseShape>IdOnly</t:BaseShape><t:AdditionalProperties>{HEADER_FIELDS}{FLAG_FIELDS}         <t:FieldURI FieldURI=\"item:ParentFolderId\"/><t:FieldURI FieldURI=\"item:HasAttachments\"/><t:FieldURI FieldURI=\"item:Size\"/></t:AdditionalProperties></m:ItemShape>\
         <m:IndexedPageItemView MaxEntriesReturned=\"{}\" Offset=\"0\" BasePoint=\"Beginning\"/>\
         <m:SortOrder><t:FieldOrder Order=\"Descending\"><t:FieldURI FieldURI=\"item:DateTimeReceived\"/></t:FieldOrder></m:SortOrder>\
         <m:ParentFolderIds>{ids}</m:ParentFolderIds>\
         <m:QueryString>{}</m:QueryString></m:FindItem>",
        limit.clamp(1, 500),
        esc(&query)
    ))?;
    let path_of: HashMap<&str, &str> = known.iter().map(|(path, id)| (id.as_str(), path.as_str())).collect();
    let first = known.first().map(|(path, _)| path.as_str()).unwrap_or_default();
    let mut out = Vec::new();
    let Some(items) = m.find("Items") else { return Ok(out) };
    for it in &items.kids {
        let Some(id) = it.child("ItemId").and_then(|i| i.attr("Id")) else { continue };
        // The folder it's in, by the id it says it belongs to (a request may span several).
        let folder = it.child("ParentFolderId").and_then(|p| p.attr("Id")).and_then(|i| path_of.get(i).copied()).unwrap_or(first);
        let key = MessageKey { account: account.to_string(), folder: folder.to_string(), validity: VALIDITY, uid: st.number(id) };
        let received = it.text_of("DateTimeReceived").and_then(jmap::utc_date).unwrap_or(0);
        let size = it.text_of("Size").and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(0);
        let mut found = mime::summary_from_header(&header_block(it), key, flags(it), size, received);
        found.has_attachments = it.text_of("HasAttachments").is_some_and(|v| v == "true");
        out.push(found);
    }
    Ok(out)
}

/// The messages of `folder` the server finds for a search (issue #4), the newest `cap` of them:
/// its words as a `QueryString` (AQS), or, with none, its read and flag conditions as a
/// `Restriction`. Those not kept yet come into its list and stay there past the window while the
/// folder has them. Their keys, and how many came in.
pub fn find_on_server(
    c: &Client,
    st: &mut State,
    store: &Store,
    account: &str,
    folder: &str,
    query: &WordQuery,
    cap: usize,
) -> Result<(Vec<MessageKey>, usize)> {
    let id = st.mailbox(folder)?.to_string();
    let mut fs = store.load_folder(account, folder)?;
    if fs.validity != VALIDITY {
        return Ok((Vec::new(), 0));
    }
    let ids = c.find(&id, query, cap.min(jmap::FOUND_MAX))?;
    let numbers: Vec<u32> = ids.iter().map(|i| st.number(i)).collect();
    let missing: Vec<String> = ids.iter().zip(&numbers).filter(|(_, n)| fs.find(**n).is_none()).map(|(i, _)| i.clone()).collect();
    let mut new = 0;
    for it in c.headers(&missing)? {
        let Some(i) = it.child("ItemId").and_then(|i| i.attr("Id")) else { continue };
        let key = MessageKey { account: account.to_string(), folder: folder.to_string(), validity: VALIDITY, uid: st.number(i) };
        if fs.find(key.uid).is_none() {
            fs.messages.push(item_summary(&it, key));
            new += 1;
        }
    }
    st.add_found(folder, &numbers);
    if new > 0 {
        sort_newest_first(&mut fs.messages);
        fs.uid_next = fs.messages.iter().map(|m| m.key.uid).max().unwrap_or(0).saturating_add(1);
        store.save_folder(account, folder, &fs)?;
    }
    Ok((numbers.iter().filter_map(|n| fs.find(*n).map(|m| m.key.clone())).collect(), new))
}

/// A `Restriction` for a search's read, flag and attachment conditions.
fn restriction(q: &WordQuery) -> String {
    let equal = |field: &str, value: &str| {
        format!("<t:IsEqualTo>{field}<t:FieldURIOrConstant><t:Constant Value=\"{value}\"/></t:FieldURIOrConstant></t:IsEqualTo>")
    };
    let mut parts = Vec::new();
    if let Some(u) = q.unread {
        parts.push(equal("<t:FieldURI FieldURI=\"message:IsRead\"/>", if u { "false" } else { "true" }));
    }
    if let Some(on) = q.flagged {
        let e = equal("<t:ExtendedFieldURI PropertyTag=\"0x1090\" PropertyType=\"Integer\"/>", "2");
        parts.push(if on { e } else { format!("<t:Not>{e}</t:Not>") });
    }
    if let Some(a) = q.attachment {
        parts.push(equal("<t:FieldURI FieldURI=\"item:HasAttachments\"/>", if a { "true" } else { "false" }));
    }
    match parts.len() {
        0 => String::new(),
        1 => format!("<m:Restriction>{}</m:Restriction>", parts.concat()),
        _ => format!("<m:Restriction><t:And>{}</t:And></m:Restriction>", parts.concat()),
    }
}

impl Client {
    /// The newest `limit` ids of a folder's messages a search finds (one page: `limit` is at most
    /// a few hundred).
    fn find(&self, folder: &str, q: &WordQuery, limit: usize) -> Result<Vec<String>> {
        let (restriction, words) = if q.text.is_empty() {
            (restriction(q), String::new())
        } else {
            (String::new(), format!("<m:QueryString>{}</m:QueryString>", esc(&q.text)))
        };
        let m = self.call_one(&format!(
            "<m:FindItem Traversal=\"Shallow\"><m:ItemShape><t:BaseShape>IdOnly</t:BaseShape><t:AdditionalProperties>{FLAG_FIELDS}\
             <t:FieldURI FieldURI=\"item:HasAttachments\"/></t:AdditionalProperties></m:ItemShape>\
             <m:IndexedPageItemView MaxEntriesReturned=\"{}\" Offset=\"0\" BasePoint=\"Beginning\"/>{restriction}\
             <m:SortOrder><t:FieldOrder Order=\"Descending\"><t:FieldURI FieldURI=\"item:DateTimeReceived\"/></t:FieldOrder></m:SortOrder>\
             <m:ParentFolderIds><t:FolderId Id=\"{}\"/></m:ParentFolderIds>{words}</m:FindItem>",
            limit.clamp(1, 1000),
            esc(folder)
        ))?;
        let Some(items) = m.find("Items") else { return Ok(Vec::new()) };
        Ok(items
            .kids
            .iter()
            .filter(|it| q.admits(&flags(it), it.text_of("HasAttachments").is_some_and(|v| v == "true")))
            .filter_map(|it| Some(it.child("ItemId")?.attr("Id")?.to_string()))
            .take(limit)
            .collect())
    }
}
