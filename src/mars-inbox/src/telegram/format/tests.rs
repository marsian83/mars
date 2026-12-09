use grammers_tl_types as tl;

use super::{marked, parse};

use tl::enums::MessageEntity as E;

fn bold(offset: i32, length: i32) -> E {
    tl::types::MessageEntityBold { offset, length }.into()
}
fn italic(offset: i32, length: i32) -> E {
    tl::types::MessageEntityItalic { offset, length }.into()
}
fn code(offset: i32, length: i32) -> E {
    tl::types::MessageEntityCode { offset, length }.into()
}
fn pre(offset: i32, length: i32) -> E {
    tl::types::MessageEntityPre {
        offset,
        length,
        language: String::new(),
    }
    .into()
}
fn strike(offset: i32, length: i32) -> E {
    tl::types::MessageEntityStrike { offset, length }.into()
}
fn link(offset: i32, length: i32, url: &str) -> E {
    tl::types::MessageEntityTextUrl {
        offset,
        length,
        url: url.to_string(),
    }
    .into()
}

#[test]
fn marks_become_entities() {
    assert_eq!(parse("*bold*"), ("bold".to_string(), vec![bold(0, 4)]));
    assert_eq!(
        parse("a *b* _c_ ~d~"),
        (
            "a b c d".to_string(),
            vec![bold(2, 1), italic(4, 1), strike(6, 1)]
        )
    );
    assert_eq!(
        parse("*_both_*"),
        ("both".to_string(), vec![bold(0, 4), italic(0, 4)])
    );
    assert_eq!(
        parse("say `x = *1*`"),
        ("say x = *1*".to_string(), vec![code(4, 7)])
    );
    assert_eq!(
        parse("```\nfn main() {}\n```"),
        ("fn main() {}".to_string(), vec![pre(0, 12)])
    );
    assert_eq!(
        parse("a ```*b*``` c"),
        ("a *b* c".to_string(), vec![pre(2, 3)])
    );
}

#[test]
fn offsets_are_utf16() {
    assert_eq!(
        parse("hi 👋 *you*"),
        ("hi 👋 you".to_string(), vec![bold(6, 3)])
    );
    assert_eq!(parse("é👋*🎉x*"), ("é👋🎉x".to_string(), vec![bold(3, 3)]));
    assert_eq!(parse("👍`👎`"), ("👍👎".to_string(), vec![code(2, 2)]));
}

#[test]
fn what_the_shell_leaves_alone_stays_plain() {
    let plain = |text: &str| assert_eq!(parse(text), (text.to_string(), vec![]), "{text}");
    plain("snake_case_name");
    plain("2 * 3 * 4");
    plain("* not bold*");
    plain("*a\nb*");
    plain("https://example.com/a_b_c_d");
    plain("**");
    plain("*a _b* c_");
    assert_eq!(
        parse("see https://x.com/*a* and *b*"),
        ("see https://x.com/*a* and b".to_string(), vec![bold(26, 1)])
    );
}

#[test]
fn entities_become_marks() {
    assert_eq!(marked("bold rest", &[bold(0, 5)]), "*bold* rest");
    assert_eq!(marked("a b c", &[bold(0, 5), italic(2, 1)]), "*a _b_ c*");
    assert_eq!(marked("both", &[bold(0, 4), italic(0, 4)]), "*_both_*");
    assert_eq!(marked("one\ntwo", &[bold(0, 7)]), "*one*\n*two*");
    assert_eq!(marked("say x", &[code(4, 1)]), "say `x`");
    assert_eq!(marked("a\nb", &[code(0, 3)]), "```a\nb```");
    assert_eq!(marked("fn x", &[pre(0, 4), bold(0, 2)]), "```fn x```");
    assert_eq!(marked("gone", &[strike(0, 4)]), "~gone~");
    assert_eq!(marked("unbelievable", &[bold(2, 6)]), "unbelievable");
    let underline: E = tl::types::MessageEntityUnderline {
        offset: 0,
        length: 2,
    }
    .into();
    assert_eq!(marked("hi", &[underline]), "hi");
}

#[test]
fn entity_offsets_are_utf16() {
    assert_eq!(marked("👋 hi", &[bold(3, 2)]), "👋 *hi*");
    assert_eq!(marked("é👋🎉x", &[bold(3, 3)]), "é👋*🎉x*");
    assert_eq!(marked("👋x", &[italic(1, 2)]), "_👋x_");
}

#[test]
fn links_under_words_are_written_after_them() {
    assert_eq!(
        marked("see site now", &[link(4, 4, "https://e.com")]),
        "see site (https://e.com) now"
    );
    assert_eq!(
        marked("https://e.com/", &[link(0, 14, "https://e.com")]),
        "https://e.com/"
    );
    assert_eq!(marked("e.com", &[link(0, 5, "http://e.com/")]), "e.com");
    assert_eq!(
        marked("a site b", &[bold(0, 8), link(2, 4, "https://e.com")]),
        "*a site* (https://e.com) *b*"
    );
}

#[test]
fn round_trips() {
    for (text, entities) in [
        ("plain words", vec![]),
        ("hi 👋 you there", vec![bold(6, 3), italic(10, 5)]),
        ("say x = 1 and go", vec![code(4, 5), strike(14, 2)]),
    ] {
        let typed = marked(text, &entities);
        assert_eq!(parse(&typed), (text.to_string(), entities), "{typed}");
    }
}
