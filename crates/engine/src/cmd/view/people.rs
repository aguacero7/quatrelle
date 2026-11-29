// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Commands: how People lays the contacts out (Home › Current view, View › Arrangement): the
//! view, and the List view's columns, sort and order.

use crate::session::{PeopleColumn, PeopleView};

use super::*;

pub(super) fn commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("contacts.view", "People's view", "People › View", people_view).params(
            r#"{"view"?: "people" (the list with a card)|"cards"|"phone" (the List view), "columns"?: [column] (those shown, in their order), "column"?: column, "on"?: bool (that one shown; default: the other way), "sort"?: column|null (null: by name), "descending"?: bool} (column: company, title, email, business, mobile, home, fax, businessAddress, homeAddress, birthday, categories, location, notes, book) → the view, columns, sort and descending"#,
        ),
    ]
}

/// The column `code` names.
fn column(code: &Value) -> Result<PeopleColumn, CmdError> {
    code.as_str().and_then(PeopleColumn::from_code).ok_or_else(|| {
        let codes: Vec<&str> = PeopleColumn::ALL.iter().map(|c| c.code()).collect();
        CmdError::Params(format!("a column is one of {}", codes.join(", ")))
    })
}

/// Everything said is checked before anything changes: a wrong value leaves the look as it was.
fn people_view(s: &mut Session, v: &Value) -> CmdResult {
    let view = match v.get("view") {
        None | Some(Value::Null) => None,
        Some(x) => Some(x.as_str().and_then(PeopleView::from_code).ok_or_else(|| CmdError::Params("`view` is people, cards or phone".into()))?),
    };
    let columns = match v.get("columns") {
        None | Some(Value::Null) => None,
        Some(Value::Array(items)) if items.len() <= 64 => Some(items.iter().map(column).collect::<Result<Vec<_>, _>>()?),
        Some(_) => return Err(CmdError::Params("`columns` is a list of columns".into())),
    };
    let one = match v.get("column") {
        None | Some(Value::Null) => None,
        Some(c) => Some(column(c)?),
    };
    let on = match v.get("on") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(_) => return Err(CmdError::Params("`on` is true or false".into())),
    };
    let sort = match v.get("sort") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(c) => Some(Some(column(c)?)),
    };
    let descending = match v.get("descending") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(_) => return Err(CmdError::Params("`descending` is true or false".into())),
    };
    if let Some(view) = view {
        s.prefs.people_view = view;
    }
    let list = &mut s.prefs.people_list;
    if let Some(columns) = columns {
        list.set_columns(&columns);
    }
    if let Some(c) = one {
        if on.unwrap_or(!list.columns.contains(&c)) {
            list.show(c);
        } else {
            list.hide(c);
        }
    }
    if let Some(sort) = sort {
        list.sort = sort;
    }
    if let Some(d) = descending {
        list.descending = d;
    }
    Ok(json!({
        "view": s.prefs.people_view.code(),
        "columns": list.columns.iter().map(|c| c.code()).collect::<Vec<_>>(),
        "sort": list.sort.map(PeopleColumn::code),
        "descending": list.descending,
    }))
}
