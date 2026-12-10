use std::collections::BTreeMap;

use mars_install_proto::CatalogKeyboard;
use mars_install_proto::CatalogTheme;
use mars_install_proto::CatalogZone;
use mars_install_proto::CopilotDefault;

use super::*;

const STRONG: &str = "violet anchor drifts under copper lanterns";

struct Rig {
    rules: AnswerRules,
}

fn rig() -> Rig {
    let keyboard = |layout: &str, name: &str| CatalogKeyboard {
        layout: layout.to_owned(),
        variant: String::new(),
        name: name.to_owned(),
        console_keymap: layout.to_owned(),
    };
    let rules = AnswerRules {
        keyboards: vec![keyboard("us", "English (US)"), keyboard("de", "German")],
        zones: vec![CatalogZone {
            id: "Europe/Berlin".to_owned(),
            country_code: "DE".to_owned(),
        }],
        locales: vec!["en_US.UTF-8".to_owned()],
        themes: vec![CatalogTheme {
            id: "mars".to_owned(),
            name: "Mars".to_owned(),
            dark: true,
            colors: BTreeMap::from([("bg".to_owned(), "#121212".to_owned())]),
            wallpaper: None,
        }],
    };
    Rig { rules }
}

fn keyboard(keymap: &str) -> Answer {
    Answer::Keyboard {
        layout: keymap.to_owned(),
        variant: String::new(),
        keymap: keymap.to_owned(),
    }
}

fn passphrase(value: &str, accept_untypable: bool) -> Answer {
    Answer::DiskPassphrase {
        value: Secret::new(value.to_owned()),
        repeat: Secret::new(value.to_owned()),
        accept_weak: false,
        accept_untypable,
    }
}

fn answer_everything(book: &mut AnswerBook, rules: &AnswerRules) {
    assert_eq!(
        book.record(rules, keyboard("us")),
        Ok(Recorded::LoadKeymap("us".to_owned()))
    );
    book.learn_typable("us", Some(TypableSet::printable_ascii()));
    let answers = [
        Answer::Language {
            locale: "en_US.UTF-8".to_owned(),
        },
        Answer::Timezone {
            zone: "Europe/Berlin".to_owned(),
        },
        Answer::Hostname {
            name: "alice-laptop".to_owned(),
        },
        Answer::User {
            name: "alice".to_owned(),
            full_name: "Alice Example".to_owned(),
            password: Secret::new("hunter2".to_owned()),
        },
        passphrase(STRONG, false),
    ];
    for answer in answers {
        assert_eq!(book.record(rules, answer), Ok(Recorded::Taken));
    }
}

#[test]
fn every_needed_answer_makes_the_final_answers() {
    let rig = rig();
    let mut book = AnswerBook::default();
    assert_eq!(book.missing(true).len(), 6);
    answer_everything(&mut book, &rig.rules);
    assert_eq!(book.missing(true), []);
    let answers = book.final_answers().unwrap();
    assert_eq!(answers.hostname, "alice-laptop");
    assert_eq!(answers.user.password.expose(), "hunter2");
    assert!(!answers.copy_wifi);
    assert_eq!(book.valid_passphrase().unwrap().expose(), STRONG);
}

#[test]
fn an_unencrypted_install_needs_no_passphrase() {
    let rig = rig();
    let mut book = AnswerBook::default();
    answer_everything(&mut book, &rig.rules);
    let mut without = AnswerBook::default();
    without.record(&rig.rules, keyboard("us")).unwrap();
    assert!(!without.missing(false).contains(&AnswerKind::DiskPassphrase));
    assert!(without.missing(true).contains(&AnswerKind::DiskPassphrase));
}

#[test]
fn answers_outside_the_lists_and_dirs_are_refused_with_codes() {
    let rig = rig();
    let mut book = AnswerBook::default();
    let refused = [
        (keyboard("fr"), AnswerProblem::UnknownLayout),
        (
            Answer::Keyboard {
                layout: "de".to_owned(),
                variant: String::new(),
                keymap: "us".to_owned(),
            },
            AnswerProblem::UnknownKeymap,
        ),
        (
            Answer::Language {
                locale: "xx_XX.UTF-8".to_owned(),
            },
            AnswerProblem::UnknownLocale,
        ),
        (
            Answer::Timezone {
                zone: "Mars/Olympus_Mons".to_owned(),
            },
            AnswerProblem::UnknownZone,
        ),
        (
            Answer::Theme {
                name: "nord".to_owned(),
            },
            AnswerProblem::UnknownTheme,
        ),
        (
            Answer::User {
                name: "root".to_owned(),
                full_name: String::new(),
                password: Secret::new(String::new()),
            },
            AnswerProblem::Reserved,
        ),
    ];
    for (answer, problem) in refused {
        let problems = book.record(&rig.rules, answer).unwrap_err();
        assert!(problems.contains(&problem), "{problem:?}: {problems:?}");
    }
    assert!(book.statuses().is_empty());
}

#[test]
fn a_rejected_answer_keeps_the_last_good_one() {
    let rig = rig();
    let mut book = AnswerBook::default();
    answer_everything(&mut book, &rig.rules);
    let bad = Answer::Hostname {
        name: "-".to_owned(),
    };
    assert!(book.record(&rig.rules, bad).is_err());
    assert_eq!(book.final_answers().unwrap().hostname, "alice-laptop");
}

#[test]
fn the_passphrase_waits_for_the_keyboard() {
    let rig = rig();
    let mut book = AnswerBook::default();
    assert_eq!(
        book.record(&rig.rules, passphrase(STRONG, false)),
        Err(vec![AnswerProblem::KeyboardFirst])
    );
    book.record(&rig.rules, keyboard("us")).unwrap();
    book.record(&rig.rules, passphrase(STRONG, false)).unwrap();
    assert_eq!(
        book.statuses()[&AnswerKind::DiskPassphrase],
        AnswerStatus::Checking
    );
    book.learn_typable("us", Some(TypableSet::printable_ascii()));
    assert_eq!(
        book.statuses()[&AnswerKind::DiskPassphrase],
        AnswerStatus::Valid
    );
}

#[test]
fn a_new_keyboard_that_cannot_type_the_passphrase_marks_it_invalid_until_confirmed() {
    let rig = rig();
    let mut book = AnswerBook::default();
    answer_everything(&mut book, &rig.rules);
    let german = format!("{STRONG} ß");
    book.learn_typable("us", Some(TypableSet::printable_ascii().with("ß")));
    book.record(&rig.rules, passphrase(&german, false)).unwrap();
    assert_eq!(
        book.statuses()[&AnswerKind::DiskPassphrase],
        AnswerStatus::Valid
    );

    book.record(&rig.rules, keyboard("de")).unwrap();
    book.learn_typable("de", Some(TypableSet::printable_ascii()));
    assert_eq!(
        book.statuses()[&AnswerKind::DiskPassphrase],
        AnswerStatus::Invalid {
            problems: vec![AnswerProblem::Untypable]
        }
    );
    assert!(book.valid_passphrase().is_none());
    assert!(book.missing(true).contains(&AnswerKind::DiskPassphrase));

    book.record(&rig.rules, passphrase(&german, true)).unwrap();
    assert_eq!(
        book.statuses()[&AnswerKind::DiskPassphrase],
        AnswerStatus::Valid
    );
}

#[test]
fn a_keymap_the_engine_could_not_read_leaves_the_keyboard_invalid() {
    let rig = rig();
    let mut book = AnswerBook::default();
    book.record(&rig.rules, keyboard("us")).unwrap();
    book.learn_typable("de", Some(TypableSet::printable_ascii()));
    assert_eq!(
        book.statuses()[&AnswerKind::Keyboard],
        AnswerStatus::Checking
    );
    assert!(book.missing(false).contains(&AnswerKind::Keyboard));
    book.learn_typable("us", None);
    assert_eq!(
        book.statuses()[&AnswerKind::Keyboard],
        AnswerStatus::Invalid {
            problems: vec![AnswerProblem::UnknownKeymap]
        }
    );
    assert!(book.final_answers().is_none());
}

#[test]
fn optional_answers_reach_the_final_answers() {
    let rig = rig();
    let mut book = AnswerBook::default();
    answer_everything(&mut book, &rig.rules);
    let key = CopilotKey {
        version: 1,
        device: "kbd".to_owned(),
        press: vec![125, 42, 194],
        holds: false,
        burst_ms: 2,
        default: CopilotDefault::RightCtrl,
    };
    let optional = [
        Answer::Theme {
            name: "mars".to_owned(),
        },
        Answer::Wifi {
            copy_profile: true,
            ssid: Some("Home".to_owned()),
        },
        Answer::SecureBootAfterFirstStart { enroll: true },
        Answer::CopilotKey {
            key: Some(key.clone()),
        },
    ];
    for answer in optional {
        book.record(&rig.rules, answer).unwrap();
    }
    let answers = book.final_answers().unwrap();
    assert_eq!(answers.theme.as_deref(), Some("mars"));
    assert!(answers.copy_wifi && answers.secure_boot_after_first_start);
    assert_eq!(answers.copilot_key, Some(key));
}

#[test]
fn the_meter_scores_against_the_other_answers() {
    let rig = rig();
    let mut book = AnswerBook::default();
    answer_everything(&mut book, &rig.rules);
    let strength = book.passphrase_strength("hunter2");
    assert!(strength.weak);
    assert_eq!(
        strength.feedback[0],
        mars_install_proto::StrengthFeedback::SameAsLogin
    );
}

#[test]
fn the_login_password_as_passphrase_follows_the_account_answer() {
    let rig = rig();
    let mut book = AnswerBook::default();
    book.record(&rig.rules, keyboard("us")).unwrap();
    book.learn_typable("us", Some(TypableSet::printable_ascii()));
    assert_eq!(
        book.record(
            &rig.rules,
            Answer::DiskPassphraseSameAsLogin { accept_weak: true }
        ),
        Ok(Recorded::Taken)
    );
    assert!(book.passphrase_same_as_login());
    assert_eq!(
        book.statuses()[&AnswerKind::DiskPassphrase],
        AnswerStatus::Invalid {
            problems: vec![AnswerProblem::UserFirst]
        }
    );
    assert!(book.valid_passphrase().is_none());
    let user = |password: &str| Answer::User {
        name: "alice".to_owned(),
        full_name: "Alice Example".to_owned(),
        password: Secret::new(password.to_owned()),
    };
    book.record(&rig.rules, user("hunter2")).unwrap();
    assert_eq!(book.valid_passphrase().unwrap().expose(), "hunter2");
    book.record(&rig.rules, user("hunter3 é")).unwrap();
    assert_eq!(
        book.statuses()[&AnswerKind::DiskPassphrase],
        AnswerStatus::Invalid {
            problems: vec![AnswerProblem::Untypable]
        }
    );
    book.record(&rig.rules, passphrase(STRONG, false)).unwrap();
    assert!(!book.passphrase_same_as_login());
    assert_eq!(book.valid_passphrase().unwrap().expose(), STRONG);
}

#[test]
fn a_weak_login_password_as_passphrase_needs_the_weak_tick() {
    let rig = rig();
    let mut book = AnswerBook::default();
    answer_everything(&mut book, &rig.rules);
    let same = |accept_weak| Answer::DiskPassphraseSameAsLogin { accept_weak };
    assert_eq!(
        book.record(&rig.rules, same(false)),
        Err(vec![AnswerProblem::Weak])
    );
    assert!(!book.passphrase_same_as_login());
    book.record(&rig.rules, same(true)).unwrap();
    assert_eq!(book.valid_passphrase().unwrap().expose(), "hunter2");
    let strong_login = Answer::User {
        name: "alice".to_owned(),
        full_name: "Alice Example".to_owned(),
        password: Secret::new(STRONG.to_owned()),
    };
    book.record(&rig.rules, strong_login).unwrap();
    let strength = book.login_password_strength().unwrap();
    assert!(!strength.weak, "{}", strength.score);
    assert!(
        !strength
            .feedback
            .contains(&mars_install_proto::StrengthFeedback::SameAsLogin)
    );
    book.record(&rig.rules, same(false)).unwrap();
    assert_eq!(book.valid_passphrase().unwrap().expose(), STRONG);
    let weak_login = Answer::User {
        name: "alice".to_owned(),
        full_name: "Alice Example".to_owned(),
        password: Secret::new("hunter2".to_owned()),
    };
    book.record(&rig.rules, weak_login).unwrap();
    assert_eq!(
        book.statuses()[&AnswerKind::DiskPassphrase],
        AnswerStatus::Invalid {
            problems: vec![AnswerProblem::Weak]
        }
    );
}

#[test]
fn accepting_untypable_characters_before_the_keymap_loads_holds_once_it_has() {
    let rig = rig();
    let mut book = AnswerBook::default();
    book.record(&rig.rules, keyboard("us")).unwrap();
    let with_accent = format!("{STRONG} é");
    book.record(&rig.rules, passphrase(&with_accent, true))
        .unwrap();
    book.learn_typable("us", Some(TypableSet::printable_ascii()));
    assert_eq!(
        book.statuses()[&AnswerKind::DiskPassphrase],
        AnswerStatus::Valid
    );
    book.record(&rig.rules, passphrase(&with_accent, false))
        .unwrap_err();
    book.record(&rig.rules, keyboard("de")).unwrap();
    book.record(&rig.rules, passphrase(&with_accent, false))
        .unwrap();
    book.learn_typable("de", Some(TypableSet::printable_ascii()));
    assert_eq!(
        book.statuses()[&AnswerKind::DiskPassphrase],
        AnswerStatus::Invalid {
            problems: vec![AnswerProblem::Untypable]
        }
    );
}

#[test]
fn the_values_show_what_was_recorded_and_outlive_the_secrets() {
    let rig = rig();
    let mut book = AnswerBook::default();
    assert_eq!(book.values(), AnswerValues::default());
    answer_everything(&mut book, &rig.rules);
    book.record(
        &rig.rules,
        Answer::Wifi {
            copy_profile: false,
            ssid: Some("Home".to_owned()),
        },
    )
    .unwrap();
    book.record(&rig.rules, Answer::CopilotKey { key: None })
        .unwrap();
    let values = book.values();
    assert_eq!(
        values.keyboard,
        Some(KeyboardValue {
            layout: "us".to_owned(),
            variant: String::new()
        })
    );
    assert_eq!(values.hostname.as_deref(), Some("alice-laptop"));
    assert_eq!(values.zone.as_deref(), Some("Europe/Berlin"));
    assert_eq!(values.wifi_ssid, None);
    assert_eq!(values.copilot, Some(false));
    book.forget_secrets();
    assert!(book.valid_passphrase().is_none());
    assert!(book.final_answers().is_none());
    assert!(book.missing(false).contains(&AnswerKind::User));
    assert_eq!(
        book.values().user,
        Some(UserValue {
            name: "alice".to_owned(),
            full_name: "Alice Example".to_owned()
        })
    );
}
