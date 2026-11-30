// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 the ArtCraft Team and the MailCraft contributors
// Copyright (c) 2026 Didier Gaudin
//! Tests of the EWS transport: people's pictures (the directory's, a contact's), in either shape
//! of the answer.

use super::*;

#[test]
fn the_directory_picture_is_fetched() {
    let mut d = crate::fakes::fake_ews::Data::default();
    d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    let server = crate::fakes::fake_ews::serve(d);
    let user = format!("{}\\{}", crate::fakes::fake_ews::DOMAIN, crate::fakes::fake_ews::USER);
    let c = Client::connect(&server.url, &user, crate::fakes::fake_ews::PASSWORD, "riley@contoso.example").unwrap();
    let (media, data) = c.user_photo("zoe@contoso.example").unwrap();
    assert_eq!(media, "image/jpeg");
    assert_eq!(data, vec![0xFF, 0xD8, 0xFF], "the bytes, not the base64 it came as");
    assert!(c.user_photo("ghost@nophoto.example").is_err(), "no picture is an answer, not a broken account");
    // Said with a bare HTTP 404 (a shared mailbox's, on Exchange 2016): a refusal, not a broken
    // connection (that set the account in error at every start); the next call goes through.
    let none = c.user_photo("support@http404.example");
    assert!(matches!(none, Err(NetError::No(_))), "{none:?}");
    assert!(none.is_err_and(|e| !e.is_fatal()));
    assert!(c.user_photo("zoe@contoso.example").is_ok());
}

#[test]
fn a_picture_answer_is_read_in_either_shape() {
    // As Exchange 2016 answers: the response element itself, no ResponseMessages list.
    let direct = parse(
        "<s:Envelope><s:Body><GetUserPhotoResponse ResponseClass=\"Success\">\
         <ResponseCode>NoError</ResponseCode><HasChanged>true</HasChanged><PictureData>/9j/</PictureData>\
         </GetUserPhotoResponse></s:Body></s:Envelope>",
    );
    assert_eq!(photo_of(&direct).unwrap(), ("image/jpeg".to_string(), vec![0xFF, 0xD8, 0xFF]));
    // As a server that wraps it does.
    let wrapped = parse(
        "<s:Envelope><s:Body><m:GetUserPhotoResponse><m:ResponseMessages><m:GetUserPhotoResponseMessage ResponseClass=\"Success\">\
         <m:ResponseCode>NoError</m:ResponseCode><m:PictureData>/9j/</m:PictureData>\
         </m:GetUserPhotoResponseMessage></m:ResponseMessages></m:GetUserPhotoResponse></s:Body></s:Envelope>",
    );
    assert_eq!(photo_of(&wrapped).unwrap().0, "image/jpeg");
    // No picture is an answer; an error is said as such.
    let none = parse(
        "<s:Envelope><s:Body><GetUserPhotoResponse ResponseClass=\"Success\"><PictureData></PictureData></GetUserPhotoResponse></s:Body></s:Envelope>",
    );
    assert!(matches!(photo_of(&none), Err(NetError::No(_))));
    let gone = parse(
        "<s:Envelope><s:Body><GetUserPhotoResponse ResponseClass=\"Error\"><ResponseCode>ErrorItemNotFound</ResponseCode></GetUserPhotoResponse></s:Body></s:Envelope>",
    );
    assert!(matches!(photo_of(&gone), Err(NetError::No(_))));
}

#[test]
fn a_contacts_picture_comes_with_the_contact() {
    let mut d = crate::fakes::fake_ews::Data::default();
    let contacts = d.folder("Contacts", None, Some("contacts"), "IPF.Contact");
    d.pim.push((
        "P1".into(),
        contacts,
        parse(
            "<t:Contact><t:GivenName>Ana</t:GivenName><t:Attachments>\
             <t:FileAttachment IsContactPhoto=\"true\"><t:AttachmentId Id=\"A1\"/><t:Name>ContactPicture.jpg</t:Name></t:FileAttachment>\
             </t:Attachments></t:Contact>",
        )
        .kids[0]
            .clone(),
    ));
    d.pim.push(("P2".into(), "contacts".into(), parse("<t:Contact><t:GivenName>Ben</t:GivenName></t:Contact>").kids[0].clone()));
    let server = crate::fakes::fake_ews::serve(d);
    let user = format!("{}{}{}", crate::fakes::fake_ews::DOMAIN, '\\', crate::fakes::fake_ews::USER);
    let c = Client::connect(&server.url, &user, crate::fakes::fake_ews::PASSWORD, "riley@contoso.example").unwrap();
    let (media, data) = c.contact_photo("P1").unwrap();
    assert_eq!(media, "image/jpeg");
    assert_eq!(data, vec![0xFF, 0xD8, 0xFF], "the bytes, not the base64 it came as");
    assert!(matches!(c.contact_photo("P2"), Err(NetError::No(_))), "a contact with no picture is an answer, not a broken account");
    assert!(matches!(c.contact_photo("ghost"), Err(NetError::No(_) | NetError::Protocol(_))), "an unknown contact is no picture either");
}
