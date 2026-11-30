// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! Moving a calendar group writes the ordinal of the group moved, and nothing Outlook made
//! ([MS-OXOCFG] 2.2.9.7: a shortcut sorts by its ordinal, so one that fits between two others
//! is all a move needs); someone else's calendar moved into a group that has no shortcut yet
//! gets one ([MS-OXOCFG] 2.2.9.5 type 2), as Outlook adds one from the address book.

use super::*;

const LINK: &str = "IPM.Microsoft.WunderBar.Link";

/// The X.500 name of someone in the fake directory.
fn dn(who: &str) -> String {
    format!("/o=Contoso/ou=Exchange Administrative Group (FYDIBOHF23SPDLT)/cn=Recipients/cn={who}")
}

/// A GUID as a shortcut property value (base64 of its 16 bytes).
fn guid(byte: u8) -> String {
    crate::imap::base64(&[byte; 16])
}

fn ordinal(bytes: &[u8]) -> String {
    crate::imap::base64(bytes)
}

/// A header of a group: Quatrelle's when `ours`, else with a stamp of someone else's.
fn header(name: &str, id: u8, ord: &[u8], ours: bool) -> String {
    let stamp = if ours { crate::ews::group_stamp(&[id; 16]) } else { 305_419_896 };
    wlink_of(
        LINK,
        3,
        4,
        name,
        &[("0x6842", "Binary", crate::imap::base64(&[id; 16])), ("0x6847", "Integer", stamp.to_string()), ("0x684B", "Binary", ordinal(ord))],
    )
}

fn names(c: &crate::ews::Client) -> Vec<String> {
    crate::ews_pim::calendar_links(c).unwrap().groups.into_iter().map(|g| g.name).collect()
}

fn setup(wlinks: Vec<String>) -> (crate::fakes::fake_ews::Server, crate::ews::Client) {
    let mut d = Data::default();
    d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    d.folder("Calendar", None, Some("calendar"), "IPF.Appointment");
    d.wlinks = wlinks;
    let server = serve(d);
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap();
    (server, c)
}

/// Moving a group of ours between two Outlook groups writes only ours: Outlook's two shortcuts
/// are exactly as they were.
#[test]
fn moving_our_group_leaves_outlooks_groups_as_they_were() {
    let outlook = [header("Autres", 0x10, &[0x10], false), header("Salles", 0x30, &[0x30], false)];
    let (server, c) = setup(vec![outlook[0].clone(), header("Équipe", 0x20, &[0x20], true), outlook[1].clone()]);
    assert_eq!(names(&c), ["Autres", "Équipe", "Salles"]);
    crate::ews_pim::move_calendar_group(&c, "Équipe", true).unwrap();
    assert_eq!(names(&c), ["Équipe", "Autres", "Salles"]);
    let kept = server.data.lock().unwrap();
    assert!(kept.wlinks.contains(&outlook[0]) && kept.wlinks.contains(&outlook[1]), "Outlook's headers were written: {:?}", kept.wlinks);
    drop(kept);
    crate::ews_pim::move_calendar_group(&c, "Équipe", false).unwrap();
    crate::ews_pim::move_calendar_group(&c, "Équipe", false).unwrap();
    assert_eq!(names(&c), ["Autres", "Salles", "Équipe"]);
    let kept = server.data.lock().unwrap();
    assert!(kept.wlinks.contains(&outlook[0]) && kept.wlinks.contains(&outlook[1]), "Outlook's headers were written: {:?}", kept.wlinks);
}

/// Two Outlook groups sharing an ordinal leave no ordinal to put ours between: the move is
/// refused, and nothing is written (the old way gave every group a new ordinal).
#[test]
fn a_move_with_no_room_between_the_neighbours_is_refused() {
    let wlinks = vec![header("Autres", 0x10, &[0x10], false), header("Salles", 0x11, &[0x10], false), header("Équipe", 0x20, &[0x20], true)];
    let (server, c) = setup(wlinks.clone());
    let e = crate::ews_pim::move_calendar_group(&c, "Équipe", true).unwrap_err();
    assert!(e.to_string().contains("room"), "{e}");
    assert_eq!(server.data.lock().unwrap().wlinks, wlinks, "nothing was written");
}

/// A header with no ordinal can't be told from the others, so nothing is put next to it.
#[test]
fn a_move_next_to_a_header_with_no_ordinal_is_refused() {
    let wlinks = vec![header("Autres", 0x10, &[], false), header("Équipe", 0x20, &[0x20], true)];
    let (server, c) = setup(wlinks.clone());
    assert!(crate::ews_pim::move_calendar_group(&c, "Équipe", true).is_err());
    assert_eq!(server.data.lock().unwrap().wlinks, wlinks, "nothing was written");
}

/// One shortcut shows the calendar's name but resolves to someone else, and the owner's isn't
/// there: that one is never moved; the owner's calendar gets a shortcut of its own instead.
#[test]
fn a_shared_calendar_whose_only_name_match_is_someone_else_is_left_alone() {
    let mut d = Data::default();
    d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    d.folder("Calendar", None, Some("calendar"), "IPF.Appointment");
    d.directory = vec![(dn("tom"), "tom@contoso.example".into())];
    let link = "IPM.Microsoft.WunderBar.Link";
    let tom = wlink_of(
        link,
        3,
        2,
        "Ana Exemple",
        &[
            ("0x6851", "String", "Équipe".into()),
            ("0x6854", "Binary", crate::imap::base64(&address_book_eid(&dn("tom")))),
            ("0x684B", "Binary", crate::imap::base64(&[0x11])),
        ],
    );
    let before = tom.clone();
    d.wlinks = vec![wlink_of(link, 3, 4, "Salles", &[("0x6842", "Binary", guid(0x20)), ("0x684B", "Binary", crate::imap::base64(&[0x10]))]), tom];
    let server = serve(d);
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap();
    crate::ews_pim::move_calendar_to_group(&c, "shared:ana@contoso.example", "Ana Exemple", "Salles").unwrap();
    let kept = server.data.lock().unwrap();
    assert!(kept.wlinks.contains(&before), "Tom's shortcut is untouched: {:?}", kept.wlinks);
    assert_eq!(kept.wlinks.len(), 3, "Ana's calendar got a shortcut of its own");
}

/// Someone else's calendar opened by their address has no shortcut in Outlook's groups: moved
/// into one, a shortcut is written for it (another user's folder, under the group's header,
/// naming them by their X.500 name, as the server's Autodiscover gives it), as Outlook adds a
/// calendar from the address book, and read back in its group by the next session. A server that
/// doesn't resolve X.500 names (grommunio) has it read back by the calendars opened by address.
#[test]
fn someone_elses_calendar_opened_by_address_goes_into_a_group() {
    let ana = "/o=Contoso/ou=Exchange Administrative Group/cn=Recipients/cn=ana";
    for grommunio in [false, true] {
        let mut d = Data::default();
        if grommunio {
            d.grommunio = crate::fakes::fake_ews::Grommunio::all();
        }
        d.folder("Inbox", None, Some("inbox"), "IPF.Note");
        d.folder("Calendar", None, Some("calendar"), "IPF.Appointment");
        d.directory = vec![(ana.into(), "ana@contoso.example".into())];
        d.wlinks = vec![header("Équipe", 0x30, &[0x10], false)];
        let server = serve(d);
        let connect = || crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap();
        let c = connect();
        crate::ews_pim::move_calendar_to_group(&c, "shared:ana@contoso.example", "Ana Exemple", "Équipe").unwrap();
        let written = server.data.lock().unwrap().wlinks.last().cloned().unwrap_or_default();
        assert!(written.contains("Ana Exemple") && written.contains(&crate::imap::base64(&address_book_eid(ana))), "{written}");
        let in_group = |c: &crate::ews::Client, opened: &[String]| {
            crate::ews_pim::calendar_links_knowing(c, opened).unwrap().links.iter().any(|l| l.email == "ana@contoso.example" && l.group == "Équipe")
        };
        assert!(in_group(&c, &[]), "grommunio {grommunio}: read back this session");
        // The next session: Exchange's directory says whose the name is; grommunio's doesn't, and
        // the calendar opened by its address does.
        let later = connect();
        assert_eq!(in_group(&later, &[]), !grommunio, "grommunio {grommunio}");
        assert!(in_group(&later, &["ana@contoso.example".to_string()]), "grommunio {grommunio}");
        // Already in it: nothing more is written.
        let count = server.data.lock().unwrap().wlinks.len();
        crate::ews_pim::move_calendar_to_group(&later, "shared:ana@contoso.example", "Ana Exemple", "Équipe").unwrap();
        assert_eq!(server.data.lock().unwrap().wlinks.len(), count);
    }
}
