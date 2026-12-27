use serde_json::{Value, json};

use super::acting::flag;
use super::commands::arg;
use super::look::{self, int};
use super::{Ev, Reader};
use crate::mailbox::{Cmd, CmdError};
use crate::util::send_if_listening;

pub(super) const PAUSE_ASK: &str = "inbox.pause_ask";
pub(super) const ANSWERED_BY_TOAST: &str = "inbox.pause_toast";
const NOTIFY: &str = "notify";
const FROM_THE_CENTER: &str = "center";
const CRITICAL: i64 = 2;
const TOAST_ICON: &str = "notifications-disabled-symbolic";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Center,
    Toast,
}

pub(super) struct Ask {
    place: Place,
    services: Vec<String>,
    toast: Option<u32>,
}

fn answers_of(cmd: &Cmd) -> Vec<(String, bool)> {
    cmd.args
        .get("answers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|answer| {
            let service = answer.get("service")?.as_str()?;
            Some((service.to_string(), answer.get("pause")?.as_bool()?))
        })
        .collect()
}

impl Reader {
    pub(super) fn ask_to_pause(&mut self, from: &str) {
        let services: Vec<String> = self
            .pausing_services()
            .into_iter()
            .filter(|service| !self.pauses.remembered.contains_key(service))
            .collect();
        if services.is_empty() {
            return;
        }
        let place = if from == FROM_THE_CENTER {
            Place::Center
        } else {
            self.post_pause_toast(&services);
            Place::Toast
        };
        self.pauses.ask = Some(Ask {
            place,
            services,
            toast: None,
        });
        self.publish_pause_ask();
    }

    fn post_pause_toast(&self, services: &[String]) {
        let app = services
            .first()
            .map(|s| look::app_name(s))
            .unwrap_or_default();
        let titles: Vec<String> = services
            .iter()
            .filter_map(|s| self.daemons.get(s).map(|d| d.service.title_or_app()))
            .collect();
        let note = json!({
            "app": "Inbox", "summary": format!("Also pause {app} notifications?"),
            "body": titles.join("\n"), "icon": TOAST_ICON, "urgency": CRITICAL,
            "said_to_others": {"summary": format!("Also pause {app} notifications?")},
            "actions": [["pause", format!("Pause {app} too")], ["leave", "Not now"],
                        ["remember", "Remember my choice"]],
            "answer_to": ANSWERED_BY_TOAST,
        });
        let posted = self.ctx.hub.ask("notify.post", note);
        let tx = self.tx.clone();
        self.ctx.spawn(async move {
            let id = posted.await.ok().and_then(Result::ok).and_then(|answer| {
                answer
                    .get("id")
                    .and_then(Value::as_u64)
                    .and_then(|id| u32::try_from(id).ok())
            });
            if let Some(id) = id {
                send_if_listening(&tx, Ev::PauseToast { id });
            }
        });
    }

    pub(super) fn pause_toast_posted(&mut self, id: u32) {
        match self.pauses.ask.as_mut() {
            Some(ask) if ask.place == Place::Toast && ask.toast.is_none() => ask.toast = Some(id),
            _ => self.dismiss_note(id),
        }
    }

    fn dismiss_note(&self, id: u32) {
        if !self
            .ctx
            .hub
            .tell(NOTIFY, "notify.dismiss", json!({"id": id}))
        {
            log::info!("inbox: no notify module to take note {id} away");
        }
    }

    pub(super) fn close_pause_ask(&mut self) {
        let Some(ask) = self.pauses.ask.take() else {
            return;
        };
        if let Some(id) = ask.toast {
            self.dismiss_note(id);
        }
        self.publish_pause_ask();
    }

    pub(super) fn publish_pause_ask(&self) {
        let Some(ask) = &self.pauses.ask else {
            self.ctx.state(
                PAUSE_ASK,
                json!({"asking": false, "where": "", "workspaces": []}),
            );
            return;
        };
        let workspaces: Vec<Value> = ask
            .services
            .iter()
            .filter_map(|service| self.daemons.get(service))
            .map(|d| json!({"service": d.service.name, "title": d.service.title_or_app(), "picture": d.service.picture()}))
            .collect();
        let place = match ask.place {
            Place::Center => "center",
            Place::Toast => "toast",
        };
        self.ctx.state(
            PAUSE_ASK,
            json!({"asking": true, "where": place, "workspaces": workspaces}),
        );
    }

    pub(super) fn pause_answer(&mut self, cmd: Cmd) {
        if self.pauses.ask.is_none() {
            return cmd
                .reply
                .err(CmdError::not_found("nothing is asked".into()));
        }
        let answers = answers_of(&cmd);
        if answers.is_empty() {
            return cmd.reply.err(CmdError::bad_request(
                "answers: [{service, pause}], at least one".into(),
            ));
        }
        self.answer_pause_ask(&answers, flag(&cmd, "remember").unwrap_or(false));
        cmd.reply.ok(json!({}));
    }

    pub(super) fn pause_toast(&mut self, cmd: Cmd) {
        if cmd.from.role.is_some() {
            let refusal = CmdError::unknown(format!("no command {ANSWERED_BY_TOAST}"));
            return cmd.reply.err(refusal);
        }
        let id = int(cmd.args.get("id"));
        let Some(ask) = self
            .pauses
            .ask
            .as_mut()
            .filter(|ask| ask.toast.is_some_and(|toast| i64::from(toast) == id))
        else {
            return cmd
                .reply
                .err(CmdError::not_found("that ask has gone".into()));
        };
        ask.toast = None;
        let (pause, remember) = match arg(&cmd, "key").as_str() {
            "pause" => (true, false),
            "remember" => (true, true),
            _ => (false, false),
        };
        let answers: Vec<(String, bool)> = ask
            .services
            .iter()
            .map(|service| (service.clone(), pause))
            .collect();
        self.answer_pause_ask(&answers, remember);
        cmd.reply.ok(json!({}));
    }

    fn answer_pause_ask(&mut self, answers: &[(String, bool)], remember: bool) {
        let asked = self
            .pauses
            .ask
            .as_ref()
            .map(|ask| ask.services.clone())
            .unwrap_or_default();
        for (service, pause) in answers.iter().filter(|(s, _)| asked.contains(s)) {
            if *pause && !self.pauses.ours.contains_key(service) {
                self.pause_for_dnd(service);
            }
            if remember {
                self.pauses.remembered.insert(service.clone(), *pause);
            }
        }
        self.close_pause_ask();
        self.settle_pauses();
        self.remember();
    }
}
