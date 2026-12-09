use serde_json::{Value, json};

use super::super::Watcher;
use super::super::agent::{AgentError, AgentRequest, Answer, Answering, Asked, Question};
use super::super::view;
use crate::mailbox::{Cmd, CmdError};

const LARGEST_PASSKEY: u32 = 999_999;

pub(super) struct Prompt {
    id: String,
    pub(super) device: String,
    question: Question,
    answer: Option<Answering>,
}

fn prompt_kind(question: Question) -> Option<&'static str> {
    match question {
        Question::Confirm => Some("bt.confirm"),
        Question::Pin => Some("bt.pin"),
        Question::Passkey => Some("bt.passkey"),
        Question::PinShown => Some("bt.pin_shown"),
        Question::PasskeyShown { .. } => Some("bt.passkey_shown"),
        Question::Authorize => None,
    }
}

fn parse_answer(question: Question, text: &str) -> Option<Answer> {
    match question {
        Question::Confirm => Some(Answer::Done),
        Question::Pin => (!text.is_empty()).then(|| Answer::Pin(text.to_string())),
        Question::Passkey => text
            .parse::<u32>()
            .ok()
            .filter(|_| text.bytes().all(|b| b.is_ascii_digit()))
            .filter(|passkey| *passkey <= LARGEST_PASSKEY)
            .map(Answer::Passkey),
        Question::PinShown | Question::PasskeyShown { .. } | Question::Authorize => None,
    }
}

fn tell_bluez(answer: Answering, outcome: Result<Answer, AgentError>) {
    if answer.send(outcome).is_err() {
        log::debug!("bluetooth: BlueZ stopped waiting for an answer");
    }
}

impl Watcher {
    pub(crate) fn agent_asks(&mut self, request: AgentRequest) {
        match request {
            AgentRequest::Ask(asked) => self.asked(asked),
            AgentRequest::Cancel => self.drop_prompt(),
        }
        self.publish();
    }

    fn asked(&mut self, asked: Asked) {
        let Asked {
            device,
            question,
            code,
            answer,
        } = asked;
        if self.acting.pairing.as_deref() != Some(device.as_str()) {
            let refusal = AgentError::Rejected("not a pairing started here".into());
            return tell_bluez(answer, Err(refusal));
        }
        let Some(kind) = prompt_kind(question) else {
            return tell_bluez(answer, Ok(Answer::Done));
        };
        if !self.shown {
            let refusal = AgentError::Canceled("the panel closed".into());
            return tell_bluez(answer, Err(refusal));
        }
        let answer = if matches!(question, Question::PinShown | Question::PasskeyShown { .. }) {
            tell_bluez(answer, Ok(Answer::Done));
            None
        } else {
            Some(answer)
        };
        self.drop_prompt();
        let entered = match question {
            Question::PasskeyShown { entered } => entered,
            _ => 0,
        };
        let s = view::read(self.objs.as_ref());
        let name = s
            .devices
            .iter()
            .find(|d| d.path == device)
            .map(|d| d.name.as_str());
        let mut prompt = Prompt {
            id: String::new(),
            device,
            question,
            answer,
        };
        let fields =
            json!({"device": prompt.device, "name": name, "code": code, "entered": entered});
        prompt.id = self.ctx.hub.prompt_add(self.ctx.id, kind, &fields);
        self.acting.prompt = Some(prompt);
    }

    pub(super) fn drop_prompt(&mut self) {
        let Some(prompt) = self.acting.prompt.take() else {
            return;
        };
        self.ctx.hub.prompt_remove(&prompt.id);
        if let Some(answer) = prompt.answer {
            tell_bluez(answer, Err(AgentError::Canceled("canceled".into())));
        }
    }

    pub(super) fn answer_prompt(&mut self, cmd: Cmd) {
        let id = cmd.args.get("id").and_then(Value::as_str);
        let Some(mut prompt) = self
            .acting
            .prompt
            .take_if(|prompt| Some(prompt.id.as_str()) == id)
        else {
            return cmd
                .reply
                .err(CmdError::not_found("no such question from BlueZ".into()));
        };
        let text = cmd
            .args
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        match (parse_answer(prompt.question, text), prompt.answer.take()) {
            (Some(answer), Some(sender)) => {
                self.ctx.hub.prompt_remove(&prompt.id);
                tell_bluez(sender, Ok(answer));
                cmd.reply.ok(json!({}));
            }
            (_, sender) => {
                prompt.answer = sender;
                self.acting.prompt = Some(prompt);
                cmd.reply.err(CmdError::bad_request(
                    "not an answer BlueZ would take".into(),
                ));
            }
        }
    }
}
