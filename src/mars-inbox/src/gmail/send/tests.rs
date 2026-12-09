use super::{Mail, Outgoing, Person, people, person, quoted_body, recipients, subject_of};

fn someone(name: &str, address: &str) -> Person {
    Person {
        name: name.into(),
        address: address.into(),
    }
}

fn asked() -> Mail {
    Mail {
        id: "a1@example.com".into(),
        subject: "Lunch".into(),
        from: someone("Alice", "alice@example.com"),
        to: vec![
            someone("You", "you@example.com"),
            someone("Frank", "frank@example.com"),
        ],
        cc: vec![
            someone("", "olivia@example.com"),
            someone("", "alice@example.com"),
        ],
        text: "Friday?\nOr Monday.".into(),
        references: vec!["z9@example.com".into()],
        ..Mail::default()
    }
}

#[test]
fn an_answer_goes_to_the_sender_or_to_everyone_but_you() {
    let (to, cc) = recipients(&asked(), "YOU@example.com", false);
    assert_eq!(
        (to, cc),
        (vec![someone("Alice", "alice@example.com")], vec![])
    );
    let (to, cc) = recipients(&asked(), "you@example.com", true);
    assert_eq!(to, [someone("Alice", "alice@example.com")]);
    assert_eq!(
        cc,
        [
            someone("Frank", "frank@example.com"),
            someone("", "olivia@example.com")
        ]
    );
}

#[test]
fn an_answer_honours_reply_to_and_your_own_mail_goes_where_it_went() {
    let mut list = asked();
    list.reply_to = vec![someone("", "list@example.com")];
    assert_eq!(
        recipients(&list, "you@example.com", false).0,
        [someone("", "list@example.com")]
    );
    let mut yours = asked();
    yours.from = someone("", "you@example.com");
    assert_eq!(
        recipients(&yours, "you@example.com", false).0,
        [someone("Frank", "frank@example.com")]
    );
}

#[test]
fn the_answer_quotes_what_it_answers_its_quote_too() {
    assert_eq!(subject_of(&asked()), "Re: Lunch");
    let body = quoted_body("Friday.", &asked());
    assert!(body.starts_with("Friday.\n\nOn "));
    assert!(body.ends_with(" Alice <alice@example.com> wrote:\n> Friday?\n> Or Monday.\n"));
    let mut cut = asked();
    cut.quote = "On Mon, Frank wrote:\n> Lunch?".into();
    assert!(
        quoted_body("Yes.", &cut)
            .ends_with("> Or Monday.\n> \n> On Mon, Frank wrote:\n> > Lunch?\n")
    );
}

#[test]
fn an_address_is_taken_as_typed_or_named_as_not_one() {
    assert_eq!(
        person(" Alice Smith <alice@example.com> ").unwrap(),
        someone("Alice Smith", "alice@example.com")
    );
    assert_eq!(
        person("frank@example.com").unwrap(),
        someone("", "frank@example.com")
    );
    assert_eq!(
        person("alice@").unwrap_err().to_string(),
        "“alice@” isn't an address."
    );
    let typed = [
        "olivia@example.com".to_string(),
        " ".to_string(),
        "nope".to_string(),
    ];
    assert_eq!(
        people(&typed).unwrap_err().to_string(),
        "“nope” isn't an address."
    );
}

#[test]
fn a_draft_keeps_its_bcc_and_names_what_it_answers() {
    let draft = Outgoing {
        from: "you@example.com".into(),
        to: vec![someone("Alice", "alice@example.com")],
        cc: Vec::new(),
        bcc: vec![someone("", "boss@example.com")],
        subject: "Re: Lunch".into(),
        answers: Some(asked()),
        body: "Friday.".into(),
        files: vec![("menu.txt".into(), "text/plain".into(), b"soup".to_vec())],
    };
    let (built, id) = draft.build(true).unwrap();
    let raw = String::from_utf8(built.formatted()).unwrap();
    assert!(raw.contains("Bcc: boss@example.com\r\n"));
    assert!(raw.contains("In-Reply-To: <a1@example.com>\r\n"));
    assert!(raw.contains("References: <z9@example.com> <a1@example.com>\r\n"));
    assert!(raw.contains(&format!("Message-ID: <{id}>\r\n")));
    assert!(raw.contains("filename=\"menu.txt\""));
    let sent = Outgoing {
        bcc: Vec::new(),
        answers: None,
        files: Vec::new(),
        ..draft
    };
    let (built, _) = sent.build(false).unwrap();
    let raw = String::from_utf8(built.formatted()).unwrap();
    assert!(!raw.contains("In-Reply-To") && !raw.contains("References"));
    let nobody = Outgoing {
        to: Vec::new(),
        ..sent
    };
    assert!(nobody.build(true).is_ok());
}
