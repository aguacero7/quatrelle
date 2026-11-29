// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! How People lays the contacts out (Home › Current view, View › Arrangement): a list beside the
//! card of the person picked, business cards, or a table (Outlook's List view) of the columns
//! chosen, sorted by one of them. Kept in the preferences (`contacts.view` sets it); the settings
//! file may say anything: a column it doesn't know is left out, a sort by one is by name.

use super::*;

/// How the contacts are laid out, as Outlook's Change View offers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PeopleView {
    /// Everyone in the side pane, the one picked as a card.
    #[default]
    People,
    /// Business cards, side by side.
    Cards,
    /// A table of the columns chosen (Outlook's List view; kept as `phone` in saved settings).
    Phone,
}

impl PeopleView {
    pub const ALL: [PeopleView; 3] = [PeopleView::People, PeopleView::Cards, PeopleView::Phone];

    /// As the preferences and the commands name it.
    pub fn code(self) -> &'static str {
        match self {
            PeopleView::People => "people",
            PeopleView::Cards => "cards",
            PeopleView::Phone => "phone",
        }
    }

    pub fn from_code(code: &str) -> Option<PeopleView> {
        PeopleView::ALL.into_iter().find(|v| v.code().eq_ignore_ascii_case(code.trim()))
    }

    /// As the interface says it (a key of the interface's catalogs).
    pub fn label(self) -> &'static str {
        match self {
            PeopleView::People => "People",
            PeopleView::Cards => "Cards",
            PeopleView::Phone => "List",
        }
    }
}

/// A column the List view can show besides the name (Outlook's List view fields).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PeopleColumn {
    Company,
    Title,
    Email,
    Business,
    Mobile,
    Home,
    Notes,
    Book,
    Fax,
    BusinessAddress,
    HomeAddress,
    Birthday,
    /// Its categories.
    Categories,
    /// Where they are: the town and country of their business address (else their home's).
    Location,
}

impl PeopleColumn {
    /// Every column, in the order the column menu lists them (and the table shows them).
    pub const ALL: [PeopleColumn; 14] = [
        PeopleColumn::Company,
        PeopleColumn::Title,
        PeopleColumn::Email,
        PeopleColumn::Business,
        PeopleColumn::Mobile,
        PeopleColumn::Home,
        PeopleColumn::Fax,
        PeopleColumn::BusinessAddress,
        PeopleColumn::HomeAddress,
        PeopleColumn::Birthday,
        PeopleColumn::Categories,
        PeopleColumn::Location,
        PeopleColumn::Notes,
        PeopleColumn::Book,
    ];

    /// As the preferences and the commands name it.
    pub fn code(self) -> &'static str {
        match self {
            PeopleColumn::Company => "company",
            PeopleColumn::Title => "title",
            PeopleColumn::Email => "email",
            PeopleColumn::Business => "business",
            PeopleColumn::Mobile => "mobile",
            PeopleColumn::Home => "home",
            PeopleColumn::Notes => "notes",
            PeopleColumn::Book => "book",
            PeopleColumn::Fax => "fax",
            PeopleColumn::BusinessAddress => "businessAddress",
            PeopleColumn::HomeAddress => "homeAddress",
            PeopleColumn::Birthday => "birthday",
            PeopleColumn::Categories => "categories",
            PeopleColumn::Location => "location",
        }
    }

    pub fn from_code(code: &str) -> Option<PeopleColumn> {
        PeopleColumn::ALL.into_iter().find(|c| c.code().eq_ignore_ascii_case(code.trim()))
    }

    /// As the interface says it (a key of the interface's catalogs).
    pub fn label(self) -> &'static str {
        match self {
            PeopleColumn::Company => "Company",
            PeopleColumn::Title => "Job title",
            PeopleColumn::Email => "Email",
            PeopleColumn::Business => "Business phone",
            PeopleColumn::Mobile => "Mobile phone",
            PeopleColumn::Home => "Home phone",
            PeopleColumn::Notes => "Notes",
            PeopleColumn::Book => "Address book",
            PeopleColumn::Fax => "Business fax",
            PeopleColumn::BusinessAddress => "Business address",
            PeopleColumn::HomeAddress => "Home address",
            PeopleColumn::Birthday => "Birthday",
            PeopleColumn::Categories => "Categories",
            PeopleColumn::Location => "Location",
        }
    }

    /// The List view arranged by it shows headings (each company, category, place).
    pub fn heads(self) -> bool {
        matches!(self, PeopleColumn::Categories | PeopleColumn::Company | PeopleColumn::Location)
    }

    /// Its place in [`PeopleColumn::ALL`].
    fn rank(self) -> usize {
        PeopleColumn::ALL.iter().position(|c| *c == self).unwrap_or(usize::MAX)
    }
}

/// What the List view shows and how it's sorted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PeopleList {
    /// The columns shown after the name, each once, in [`PeopleColumn::ALL`]'s order.
    #[serde(deserialize_with = "known_columns")]
    pub columns: Vec<PeopleColumn>,
    /// Sorted by this column (`None`: by name).
    #[serde(deserialize_with = "known_column")]
    pub sort: Option<PeopleColumn>,
    pub descending: bool,
}

impl Default for PeopleList {
    fn default() -> Self {
        PeopleList { columns: PEOPLE_COLUMNS_AT_FIRST.to_vec(), sort: None, descending: false }
    }
}

/// The List view's columns at first.
pub const PEOPLE_COLUMNS_AT_FIRST: [PeopleColumn; 5] =
    [PeopleColumn::Company, PeopleColumn::Title, PeopleColumn::Email, PeopleColumn::Business, PeopleColumn::Mobile];

impl PeopleList {
    /// Column `c` shown, in the order the menu lists them.
    pub fn show(&mut self, c: PeopleColumn) {
        if !self.columns.contains(&c) {
            self.columns.push(c);
            self.columns.sort_by_key(|x| x.rank());
        }
    }

    /// Column `c` left out (and the sort by it, by name again).
    pub fn hide(&mut self, c: PeopleColumn) {
        self.columns.retain(|x| *x != c);
        if self.sort == Some(c) {
            self.sort = None;
        }
    }

    /// `columns` shown, each once, in their order (an unknown one was already left out).
    pub fn set_columns(&mut self, columns: &[PeopleColumn]) {
        self.columns.clear();
        for c in columns {
            self.show(*c);
        }
        if let Some(c) = self.sort
            && !self.columns.contains(&c)
        {
            self.sort = None;
        }
    }
}

/// The columns as saved: those this version knows, each once, in their order.
fn known_columns<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<PeopleColumn>, D::Error> {
    let read = <Value as Deserialize>::deserialize(d)?;
    let mut list = PeopleList { columns: Vec::new(), sort: None, descending: false };
    for c in read.as_array().into_iter().flatten().take(64).filter_map(|c| c.as_str().and_then(PeopleColumn::from_code)) {
        list.show(c);
    }
    Ok(list.columns)
}

/// The sort as saved: a column this version knows, else by name.
fn known_column<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<PeopleColumn>, D::Error> {
    let read = <Value as Deserialize>::deserialize(d)?;
    Ok(read.as_str().and_then(PeopleColumn::from_code))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The look as an older version saved it in the window's settings reads the same; what this
    /// version doesn't know is left out, never refused.
    #[test]
    fn the_list_reads_what_it_knows() {
        let read: PeopleList = serde_json::from_value(json!({"columns": ["mobile", "book"], "sort": "book", "descending": true})).unwrap();
        assert_eq!(
            (read.columns.as_slice(), read.sort, read.descending),
            (&[PeopleColumn::Mobile, PeopleColumn::Book][..], Some(PeopleColumn::Book), true)
        );
        let odd: PeopleList =
            serde_json::from_value(json!({"columns": ["book", "shoeSize", 7, "book", "company", {"a": 1}], "sort": "shoeSize"})).unwrap();
        assert_eq!(odd.columns, [PeopleColumn::Company, PeopleColumn::Book], "known ones, once, in order");
        assert_eq!(odd.sort, None);
        let none: PeopleList = serde_json::from_value(json!({"columns": "all", "sort": 3})).unwrap();
        assert!(none.columns.is_empty() && none.sort.is_none());
        assert_eq!(serde_json::to_value(PeopleView::Phone).unwrap(), json!("phone"), "as the window's settings had it");
        for c in PeopleColumn::ALL {
            assert_eq!(serde_json::to_value(c).unwrap(), json!(c.code()));
            assert_eq!(PeopleColumn::from_code(c.code()), Some(c));
        }
        let mut list = PeopleList { sort: Some(PeopleColumn::Email), ..Default::default() };
        list.hide(PeopleColumn::Email);
        assert_eq!(list.sort, None, "by name once its column goes");
    }
}
