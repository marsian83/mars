use super::notice::{Undone, held_count};

const NOTICE: &str = r#"{"updated": "2026-12-08T14:03:00+01:00", "snapshot": 12, "kept": "@undone-20261209-061500"}"#;

#[test]
fn parses_what_mars_undo_writes() {
    let undone = Undone::parse(NOTICE).expect("a notice");
    assert_eq!(undone.kept, "@undone-20261209-061500");
    assert!(Undone::parse("not json").is_none());
    assert!(Undone::parse(r#"{"updated": "x", "kept": ""}"#).is_none());
}

#[test]
fn shows_once_per_undo() {
    let undone = Undone::parse(NOTICE).expect("a notice");
    assert!(undone.is_new(None));
    assert!(undone.is_new(Some("@undone-20261101-000000")));
    assert!(!undone.is_new(Some("@undone-20261209-061500")));
    assert!(!undone.is_new(Some("@undone-20261209-061500\n")));
}

#[test]
fn words_name_the_day_and_the_held_packages() {
    let undone = Undone::parse(NOTICE).expect("a notice");
    let (title, body) = undone.words(0);
    assert_eq!(title, "Your update was undone");
    assert_eq!(
        body,
        "The update of 8 December kept your computer from starting right. It was undone, and your computer is back to how it was before."
    );
    assert!(
        undone
            .words(1)
            .1
            .ends_with(" 1 package waits for a newer version.")
    );
    assert!(
        undone
            .words(3)
            .1
            .ends_with(" 3 packages wait for a newer version.")
    );
}

#[test]
fn an_unknown_date_says_the_last_update() {
    let undone = Undone::parse(r#"{"updated": "unknown", "kept": "@undone-1"}"#).expect("a notice");
    assert!(undone.words(0).1.starts_with("The last update kept"));
}

#[test]
fn the_notice_says_how_many_held_packages_are_installed() {
    let with = r#"{"updated": "x", "snapshot": 3, "kept": "@undone-1", "waiting": 2}"#;
    assert_eq!(Undone::parse(with).expect("a notice").waiting(), Some(2));
    assert_eq!(Undone::parse(NOTICE).expect("a notice").waiting(), None);
}

#[test]
fn held_counts_lines_with_something_on_them() {
    assert_eq!(held_count(""), 0);
    assert_eq!(held_count("linux\t6.1\n\nmesa\t25.0\n"), 2);
}
