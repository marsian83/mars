use std::collections::VecDeque;

use serde_json::{Value, json};

use super::*;
use crate::asking::Question;

struct FakeAsker {
    answers: VecDeque<Result<&'static str, Unanswered>>,
    asked: Vec<Value>,
}

impl Asker for &mut FakeAsker {
    fn ask(&mut self, question: &Question<'_>) -> Result<Answer, Unanswered> {
        self.asked.push(question.to_args());
        let answer = self.answers.pop_front().expect("one answer per question");
        answer.map(|text| Answer(text.to_owned()))
    }
}

struct Talk {
    replies: Vec<String>,
    asked: Vec<Value>,
}

fn talk<const N: usize>(sent: &str, answers: [Result<&'static str, Unanswered>; N]) -> Talk {
    let mut asker = FakeAsker {
        answers: VecDeque::from(answers),
        asked: Vec::new(),
    };
    let mut output = Vec::new();
    Session::new(sent.as_bytes(), &mut output, &mut asker)
        .run()
        .unwrap();
    let output = String::from_utf8(output).unwrap();
    let mut replies: Vec<String> = output.lines().map(str::to_owned).collect();
    let greeting = replies.remove(0);
    assert!(greeting.starts_with("OK Pleased to meet you"));
    Talk {
        replies,
        asked: asker.asked,
    }
}

#[test]
fn a_passphrase_is_asked_with_the_callers_words_and_sent_back() {
    let uid = getuid().as_raw();
    let talk = talk(
        &format!(
            "OPTION owner=4242/{uid} laptop\nSETDESC Unlock%0Athe key\nSETPROMPT Passphrase:\n\
             setok _OK\nSETCANCEL _Cancel\nGETPIN\nBYE\nNOP\n"
        ),
        [Ok("50%")],
    );
    assert_eq!(
        talk.replies,
        [
            "OK",
            "OK",
            "OK",
            "OK",
            "OK",
            "D 50%25",
            "OK",
            "OK closing connection"
        ]
    );
    assert_eq!(
        talk.asked,
        [json!({
            "kind": "passphrase",
            "description": "Unlock\nthe key",
            "prompt": "Passphrase:",
            "error": null,
            "ok": "_OK",
            "cancel": "_Cancel",
            "new": false,
            "refusable": false,
            "pid": 4242,
        })]
    );
}

#[test]
fn an_error_is_shown_once() {
    let talk = talk(
        "SETERROR Bad Passphrase\nGETPIN\nGETPIN\n",
        [Ok("a"), Ok("b")],
    );
    assert_eq!(talk.asked[0]["error"], "Bad Passphrase");
    assert_eq!(talk.asked[1]["error"], Value::Null);
}

#[test]
fn a_new_passphrase_counts_as_repeated_once() {
    let talk = talk("SETREPEAT Repeat:\nGETPIN\nGETPIN\n", [Ok("a"), Ok("b")]);
    assert_eq!(
        talk.replies,
        ["OK", "S PIN_REPEATED", "D a", "OK", "D b", "OK"]
    );
    assert_eq!(talk.asked[0]["new"], true);
    assert_eq!(talk.asked[1]["new"], false);
}

#[test]
fn an_empty_passphrase_is_just_ok() {
    assert_eq!(talk("GETPIN\n", [Ok("")]).replies, ["OK"]);
}

#[test]
fn unanswered_passphrases_give_pinentrys_errors() {
    for (why, reply) in [
        (
            Unanswered::Dismissed,
            "ERR 83886179 Operation cancelled <Pinentry>",
        ),
        (
            Unanswered::Unavailable,
            "ERR 83886179 Operation cancelled <Pinentry>",
        ),
        (Unanswered::TimedOut, "ERR 83886142 Timeout <Pinentry>"),
    ] {
        assert_eq!(talk("GETPIN\n", [Err(why)]).replies, [reply]);
    }
}

#[test]
fn a_caller_gone_mid_question_gets_no_reply() {
    let talk = talk("GETPIN\nGETPIN\n", [Err(Unanswered::CallerGone)]);
    assert!(talk.replies.is_empty());
}

#[test]
fn a_confirmation_is_not_confirmed_only_by_the_no_button() {
    let plain = talk("SETCANCEL No\nCONFIRM\n", [Err(Unanswered::Dismissed)]);
    assert_eq!(
        plain.replies[1],
        "ERR 83886179 Operation cancelled <Pinentry>"
    );
    assert_eq!(plain.asked[0]["cancel"], "No");

    let with_no = talk(
        "SETCANCEL Stop\nSETNOTOK No\nCONFIRM --focus=ok\n",
        [Err(Unanswered::Refused)],
    );
    assert_eq!(with_no.replies[2], "ERR 83886194 Not confirmed <Pinentry>");
    assert_eq!(with_no.asked[0]["cancel"], "No");
    assert_eq!(with_no.asked[0]["refusable"], true);

    let escaped = talk("SETNOTOK No\nCONFIRM\n", [Err(Unanswered::Dismissed)]);
    assert_eq!(
        escaped.replies[1],
        "ERR 83886179 Operation cancelled <Pinentry>"
    );
}

#[test]
fn messages_need_no_answer() {
    for command in ["MESSAGE", "CONFIRM --one-button"] {
        let talk = talk(
            &format!("SETCANCEL No\n{command}\n"),
            [Err(Unanswered::Dismissed)],
        );
        assert_eq!(talk.replies, ["OK", "OK"]);
        assert_eq!(talk.asked[0]["kind"], "message");
        assert_eq!(talk.asked[0]["cancel"], Value::Null);
    }
}

#[test]
fn reset_forgets_the_words_but_not_the_owner() {
    let uid = getuid().as_raw();
    let talk = talk(
        &format!("OPTION owner=7/{uid} laptop\nSETDESC Old\nRESET\nGETPIN\n"),
        [Ok("a")],
    );
    assert_eq!(talk.asked[0]["description"], Value::Null);
    assert_eq!(talk.asked[0]["pid"], 7);
}

#[test]
fn gpg_agents_opening_lines_all_succeed() {
    let talk = talk(
        "OPTION grab\nOPTION ttyname=/dev/pts/1\nOPTION default-ok=_OK\nGETINFO flavor\n\
         SETTIMEOUT 30\nSETKEYINFO --clear\nSETQUALITYBAR Quality:\n# a comment\n\nNOP\n",
        [],
    );
    assert_eq!(
        talk.replies,
        ["OK", "OK", "OK", "D mars", "OK", "OK", "OK", "OK", "OK"]
    );
}

#[test]
fn unknown_commands_and_bad_arguments_are_refused() {
    let talk = talk("BOGUS\nGETINFO bogus\nOPTION\n", []);
    assert_eq!(
        talk.replies,
        [
            "ERR 83886355 Unknown IPC command <Pinentry>",
            "ERR 83886360 IPC parameter error <Pinentry>",
            "ERR 83886356 IPC syntax error <Pinentry>",
        ]
    );
}
