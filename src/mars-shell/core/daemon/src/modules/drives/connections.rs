use std::collections::BTreeMap;
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

use super::address::Address;
use super::mount_helper::{Answer, Keep, Login, MountHelper, Need, PasswordAsk, Question, Said};
use super::{Done, TIMEOUT};
use crate::mailbox::CmdError;
use crate::util::send_if_listening;

pub(super) const TOPIC: &str = "drives.connecting";
const STEP_LIMIT: Duration = Duration::from_mins(2);
const STOP_WAIT: Duration = Duration::from_secs(5);
const ASK_LIMIT: Duration = Duration::from_mins(5);
const ASKED_FIELDS: [Need; 3] = [Need::User, Need::Domain, Need::Password];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum Ask {
    Login {
        title: String,
        message: String,
        asks: Vec<Need>,
        user: String,
        domain: String,
        anonymous: bool,
        remember: bool,
        failed: u32,
    },
    Question {
        title: String,
        message: String,
        choices: Vec<String>,
    },
}

fn title_and_message(text: &str) -> (String, String) {
    match text.split_once('\n') {
        Some((title, message)) => (title.to_string(), message.trim().to_string()),
        None => (String::new(), text.to_string()),
    }
}

impl Ask {
    fn login(asked: PasswordAsk, failed: u32) -> Ask {
        let (title, message) = title_and_message(&asked.message);
        Ask::Login {
            title,
            message,
            asks: ASKED_FIELDS
                .into_iter()
                .filter(|need| asked.needs.contains(need))
                .collect(),
            user: asked.user,
            domain: asked.domain,
            anonymous: asked.needs.contains(&Need::Anonymous),
            remember: asked.needs.contains(&Need::Saving),
            failed,
        }
    }

    fn question(asked: Question) -> Ask {
        let (title, message) = title_and_message(&asked.message);
        Ask::Question {
            title,
            message,
            choices: asked.choices,
        }
    }

    fn answer_from(&self, args: &Value) -> Result<Answer, CmdError> {
        match self {
            Ask::Login {
                user,
                domain,
                anonymous,
                remember,
                ..
            } => {
                if args["anonymous"].as_bool() == Some(true) {
                    return if *anonymous {
                        Ok(Answer::Anonymous)
                    } else {
                        Err(CmdError::bad_request("this server takes no guests".into()))
                    };
                }
                let keep: Keep = match &args["remember"] {
                    Value::Null => Keep::default(),
                    named => serde_json::from_value(named.clone()).map_err(|_| {
                        CmdError::bad_request("remember: never, session or forever".into())
                    })?,
                };
                let text =
                    |key: &str, default: &str| args[key].as_str().unwrap_or(default).to_string();
                Ok(Answer::Login(Login {
                    user: text("user", user),
                    domain: text("domain", domain),
                    password: text("password", ""),
                    keep: if *remember { keep } else { Keep::Never },
                }))
            }
            Ask::Question { choices, .. } => {
                let choice = args["choice"]
                    .as_u64()
                    .and_then(|choice| usize::try_from(choice).ok())
                    .filter(|choice| *choice < choices.len())
                    .ok_or_else(|| {
                        CmdError::bad_request("choice: one of the choices' index".into())
                    })?;
                Ok(Answer::Choice(choice))
            }
        }
    }
}

#[derive(Serialize)]
struct Row {
    id: String,
    uri: String,
    server: String,
    window: Option<String>,
    ask: Option<Ask>,
}

struct Open {
    row: Row,
    answers: UnboundedSender<Answer>,
}

#[derive(Default)]
pub(super) struct Connections {
    started: u64,
    open: BTreeMap<String, Open>,
}

impl Connections {
    pub(super) fn add(
        &mut self,
        address: &Address,
        window: Option<String>,
    ) -> (String, UnboundedReceiver<Answer>) {
        self.started += 1;
        let id = format!("c{}", self.started);
        let (answers, heard) = mpsc::unbounded_channel();
        let row = Row {
            id: id.clone(),
            uri: address.as_str().to_string(),
            server: address.server().to_string(),
            window,
            ask: None,
        };
        self.open.insert(id.clone(), Open { row, answers });
        (id, heard)
    }

    pub(super) fn asked(&mut self, id: &str, ask: Ask) {
        if let Some(open) = self.open.get_mut(id) {
            open.row.ask = Some(ask);
        }
    }

    pub(super) fn ended(&mut self, id: &str) {
        self.open.remove(id);
    }

    pub(super) fn answer(&mut self, args: &Value) -> Result<(), CmdError> {
        let id = args["id"]
            .as_str()
            .ok_or_else(|| CmdError::bad_request("id: the connection's id".into()))?;
        let open = self
            .open
            .get_mut(id)
            .ok_or_else(|| CmdError::not_found(format!("no connection {id}")))?;
        let Some(ask) = &open.row.ask else {
            return Err(CmdError::bad_request(format!(
                "{} asks nothing now",
                open.row.uri
            )));
        };
        let answer = ask.answer_from(args)?;
        open.row.ask = None;
        send_if_listening(&open.answers, answer);
        Ok(())
    }

    pub(super) fn cancel(&mut self, args: &Value) -> Result<(), CmdError> {
        let (id, window) = (args["id"].as_str(), args["window"].as_str());
        if id.is_none() && window.is_none() {
            return Err(CmdError::bad_request(
                "id or window: the connection to cancel".into(),
            ));
        }
        let canceled: Vec<&Open> = self
            .open
            .values()
            .filter(|open| {
                id.is_none_or(|id| open.row.id == id)
                    && window.is_none_or(|window| open.row.window.as_deref() == Some(window))
            })
            .collect();
        if canceled.is_empty() {
            return Err(CmdError::not_found("no such connection".into()));
        }
        for open in canceled {
            send_if_listening(&open.answers, Answer::Cancel);
        }
        Ok(())
    }

    #[must_use]
    pub(super) fn rows(&self) -> Vec<Value> {
        self.open
            .values()
            .map(|open| serde_json::to_value(&open.row).expect("a connection row has plain fields"))
            .collect()
    }
}

fn canceled() -> CmdError {
    CmdError::canceled("the connection was canceled".into())
}

async fn stopped(mut helper: MountHelper) -> CmdError {
    if helper.answer(&Answer::Cancel).await.is_ok() {
        let ending = tokio::time::timeout(STOP_WAIT, helper.next()).await;
        if ending.is_err() {
            log::info!("drives: mars-mount did not stop within {STOP_WAIT:?}");
        }
    }
    canceled()
}

pub(super) async fn connected(
    id: String,
    address: Address,
    told: UnboundedSender<Done>,
    mut answers: UnboundedReceiver<Answer>,
) -> Result<String, CmdError> {
    let mut helper = MountHelper::start(&address).await?;
    let mut logins_tried = 0;
    loop {
        let said = tokio::select! {
            said = tokio::time::timeout(STEP_LIMIT, helper.next()) => said.map_err(|_| {
                CmdError::new(TIMEOUT, format!("{} did not answer", address.server()))
            })??,
            Some(Answer::Cancel) = answers.recv() => return Err(stopped(helper).await),
        };
        let ask = match said {
            Said::Mounted(path) => return Ok(path),
            Said::Failed { code, message } => return Err(CmdError::new(code, message)),
            Said::Password(asked) => Ask::login(asked, logins_tried),
            Said::Question(asked) => Ask::question(asked),
        };
        if matches!(ask, Ask::Login { .. }) {
            logins_tried += 1;
        }
        let id = id.clone();
        send_if_listening(&told, Done::Asked { id, ask });
        let answer = tokio::time::timeout(ASK_LIMIT, answers.recv())
            .await
            .map_err(|_| CmdError::new(TIMEOUT, "nobody answered".into()))?
            .unwrap_or(Answer::Cancel);
        if answer == Answer::Cancel {
            return Err(stopped(helper).await);
        }
        helper.answer(&answer).await?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn login_ask(needs: Vec<Need>) -> Ask {
        Ask::login(
            PasswordAsk {
                needs,
                user: "me".into(),
                domain: "WORKGROUP".into(),
                message: "Authentication Required\nEnter password for “me” on “box”:".into(),
            },
            0,
        )
    }

    #[test]
    fn a_login_ask_names_its_fields_and_title() {
        let ask = login_ask(vec![Need::Password, Need::Saving, Need::User]);
        let Ask::Login {
            title,
            message,
            asks,
            remember,
            anonymous,
            ..
        } = &ask
        else {
            panic!("a login ask");
        };
        assert_eq!(title, "Authentication Required");
        assert_eq!(message, "Enter password for “me” on “box”:");
        assert_eq!(asks, &[Need::User, Need::Password]);
        assert!(*remember && !*anonymous);
    }

    #[test]
    fn an_answer_fills_what_was_left_out_from_the_ask() {
        let ask = login_ask(vec![Need::Password]);
        let answer = ask
            .answer_from(&json!({"password": "pw", "remember": "forever"}))
            .unwrap();
        assert_eq!(
            answer,
            Answer::Login(Login {
                user: "me".into(),
                domain: "WORKGROUP".into(),
                password: "pw".into(),
                keep: Keep::Never,
            })
        );
        let saving = login_ask(vec![Need::Password, Need::Saving]);
        let Answer::Login(login) = saving
            .answer_from(&json!({"password": "pw", "remember": "session"}))
            .unwrap()
        else {
            panic!("a login");
        };
        assert_eq!(login.keep, Keep::Session);
        let refused = ask.answer_from(&json!({"anonymous": true})).unwrap_err();
        assert_eq!(refused.code, "bad_request");
    }

    #[test]
    fn a_question_takes_only_one_of_its_choices() {
        let ask = Ask::question(Question {
            message: "Identity Verification Failed\nThe identity is new.".into(),
            choices: vec!["Log In Anyway".into(), "Cancel Login".into()],
        });
        assert_eq!(
            ask.answer_from(&json!({"choice": 0})).unwrap(),
            Answer::Choice(0)
        );
        for bad in [json!({"choice": 2}), json!({"choice": -1}), json!({})] {
            assert!(ask.answer_from(&bad).is_err(), "{bad}");
        }
    }
}
