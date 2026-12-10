use std::borrow::Cow;

use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::ClientMsg;
use super::Request;
use crate::answer::Answer;
use crate::repair::RepairAction;
use crate::scan::DiskId;
use crate::secret::Secret;

const CHECK_PASSPHRASE: &str = "check_passphrase";
const ANSWER: &str = "answer";
const REPAIR: &str = "repair";
const USER: &str = "user";
const DISK_PASSPHRASE: &str = "disk_passphrase";
const UNLOCK: &str = "unlock";

#[derive(Deserialize)]
struct Head<'line> {
    id: u64,
    #[serde(borrow)]
    t: Cow<'line, str>,
}

#[derive(Deserialize)]
struct KindOf<'line> {
    #[serde(borrow)]
    kind: Cow<'line, str>,
}

#[derive(Deserialize)]
struct AnswerHead<'line> {
    #[serde(borrow)]
    answer: KindOf<'line>,
}

#[derive(Deserialize)]
struct ActionHead<'line> {
    #[serde(borrow)]
    action: KindOf<'line>,
}

#[derive(Deserialize)]
struct AnswerBody<T> {
    answer: T,
}

#[derive(Deserialize)]
struct ActionBody<T> {
    action: T,
}

#[derive(Deserialize)]
struct CheckPassphraseBody {
    #[serde(default)]
    value: Option<Secret>,
    #[serde(default)]
    same_as_login: bool,
}

#[derive(Deserialize)]
struct UserAnswer {
    name: String,
    #[serde(default)]
    full_name: String,
    password: Secret,
}

#[derive(Deserialize)]
struct PassphraseAnswer {
    value: Secret,
    repeat: Secret,
    #[serde(default)]
    accept_weak: bool,
    #[serde(default)]
    accept_untypable: bool,
}

#[derive(Deserialize)]
struct UnlockAction {
    disk: DiskId,
    #[serde(default)]
    secret: Option<Secret>,
}

impl ClientMsg {
    pub fn from_line(line: &[u8]) -> serde_json::Result<Self> {
        let head: Head<'_> = serde_json::from_slice(line)?;
        let request = match head.t.as_ref() {
            CHECK_PASSPHRASE => {
                let body: CheckPassphraseBody = serde_json::from_slice(line)?;
                Request::CheckPassphrase {
                    value: body.value,
                    same_as_login: body.same_as_login,
                }
            }
            ANSWER => match secret_answer(line)? {
                Some(answer) => Request::Answer { answer },
                None => return serde_json::from_slice(line),
            },
            REPAIR => match secret_action(line)? {
                Some(action) => Request::Repair { action },
                None => return serde_json::from_slice(line),
            },
            _ => return serde_json::from_slice(line),
        };
        Ok(Self {
            id: head.id,
            request,
        })
    }
}

fn secret_answer(line: &[u8]) -> serde_json::Result<Option<Answer>> {
    let head: AnswerHead<'_> = serde_json::from_slice(line)?;
    let answer = match head.answer.kind.as_ref() {
        USER => {
            let user: UserAnswer = answer_of(line)?;
            Answer::User {
                name: user.name,
                full_name: user.full_name,
                password: user.password,
            }
        }
        DISK_PASSPHRASE => {
            let typed: PassphraseAnswer = answer_of(line)?;
            Answer::DiskPassphrase {
                value: typed.value,
                repeat: typed.repeat,
                accept_weak: typed.accept_weak,
                accept_untypable: typed.accept_untypable,
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(answer))
}

fn secret_action(line: &[u8]) -> serde_json::Result<Option<RepairAction>> {
    let head: ActionHead<'_> = serde_json::from_slice(line)?;
    if head.action.kind != UNLOCK {
        return Ok(None);
    }
    let body: ActionBody<UnlockAction> = serde_json::from_slice(line)?;
    Ok(Some(RepairAction::Unlock {
        disk: body.action.disk,
        secret: body.action.secret,
    }))
}

fn answer_of<T: DeserializeOwned>(line: &[u8]) -> serde_json::Result<T> {
    let body: AnswerBody<T> = serde_json::from_slice(line)?;
    Ok(body.answer)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn both_ways(wire: &serde_json::Value) {
        let line = serde_json::to_vec(wire).unwrap();
        let direct = ClientMsg::from_line(&line).unwrap();
        let generic: ClientMsg = serde_json::from_slice(&line).unwrap();
        assert!(direct == generic, "{wire}");
    }

    #[test]
    fn secret_requests_read_the_same_as_through_the_tagged_enum() {
        for wire in [
            json!({"t": "check_passphrase", "id": 1, "value": "correct horse"}),
            json!({"t": "check_passphrase", "id": 2, "same_as_login": true}),
            json!({"id": 3, "t": "answer", "answer": {"kind": "user", "name": "alice",
                   "password": "hunter2"}}),
            json!({"t": "answer", "id": 4, "answer": {"repeat": "a b", "kind": "disk_passphrase",
                   "value": "a b", "accept_untypable": true}}),
            json!({"t": "answer", "id": 5, "answer": {"kind": "hostname", "name": "alice-mars"}}),
            json!({"t": "repair", "id": 6, "action": {"kind": "unlock", "disk": "serial-A",
                   "secret": "x"}}),
            json!({"t": "repair", "id": 7, "action": {"kind": "unlock", "disk": "serial-A"}}),
            json!({"t": "repair", "id": 8, "action": {"kind": "close_terminal"}}),
            json!({"t": "rescan", "id": 9}),
        ] {
            both_ways(&wire);
        }
    }

    #[test]
    fn a_password_with_a_quote_and_an_accent_survives_the_line() {
        let password = "pa\"ss é\\wörd";
        let msg = ClientMsg {
            id: 12,
            request: Request::Answer {
                answer: Answer::User {
                    name: "alice".to_owned(),
                    full_name: "Élise Example".to_owned(),
                    password: Secret::new(password.to_owned()),
                },
            },
        };
        let line = serde_json::to_vec(&msg).unwrap();
        let read = ClientMsg::from_line(&line).unwrap();
        let Request::Answer {
            answer:
                Answer::User {
                    password: read_password,
                    full_name,
                    ..
                },
        } = &read.request
        else {
            panic!("a user answer")
        };
        assert_eq!(read_password.expose(), password);
        assert_eq!(full_name, "Élise Example");
        assert!(read == msg);
    }

    #[test]
    fn an_escaped_accent_in_a_secret_reads_as_the_accent() {
        let line = r#"{"t":"answer","id":3,"answer":{"kind":"disk_passphrase","value":"pa\"ss \u00e9 é","repeat":"pa\"ss \u00e9 é"}}"#;
        let read = ClientMsg::from_line(line.as_bytes()).unwrap();
        let Request::Answer {
            answer: Answer::DiskPassphrase { value, repeat, .. },
        } = &read.request
        else {
            panic!("a passphrase answer")
        };
        assert_eq!(value.expose(), "pa\"ss é é");
        assert_eq!(repeat.expose(), value.expose());
    }

    #[test]
    fn a_line_without_an_id_or_with_an_unknown_request_does_not_read() {
        assert!(ClientMsg::from_line(br#"{"t":"check_passphrase","value":"x"}"#).is_err());
        assert!(ClientMsg::from_line(br#"{"t":"format_everything","id":1}"#).is_err());
        assert!(
            ClientMsg::from_line(br#"{"t":"answer","id":1,"answer":{"kind":"user"}}"#).is_err()
        );
    }
}
