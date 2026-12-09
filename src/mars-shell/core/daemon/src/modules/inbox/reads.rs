use std::collections::HashMap;

use serde_json::{Value, json};

use super::bridge::{self, BridgeError};
use super::commands::{arg, arg_key};
use super::look::{self, text};
use super::{Reader, now_s};
use crate::mailbox::{Cmd, CmdError, Reply};
use crate::util::py;

mod details;
mod found;
mod people;
mod receipts;

pub(super) use details::details;
use found::{found_rows, starred_rows};
use people::people_rows;
use receipts::{Heard, info_sections};

const FIND_MOST: u32 = 60;
const PEOPLE_MOST: u32 = 8;
const STARRED_MOST: u32 = 200;

pub(super) struct ReadCall {
    pub method: &'static str,
    pub args: Vec<Value>,
}

pub(super) fn failed(why: &BridgeError) -> CmdError {
    CmdError::new("failed", why.to_string())
}

impl Reader {
    pub(super) fn read_verb(&self, cmd: Cmd) {
        match cmd.verb.as_str() {
            "inbox.search" => self.search(cmd),
            "inbox.message_info" => self.message_info(cmd),
            "inbox.starred" => self.starred(cmd),
            "inbox.chat_info" => self.chat_info(cmd),
            "inbox.draft" => self.draft(cmd),
            "inbox.people" => self.people(cmd),
            other => cmd
                .reply
                .err(CmdError::unknown(format!("no command {other}"))),
        }
    }

    pub(super) fn answer_shaped<F>(&self, reply: Reply, service: &str, call: ReadCall, shape: F)
    where
        F: FnOnce(Value) -> Value + Send + 'static,
    {
        if let Err(refused) = bridge::gate(call.method, self.ctx.acting()) {
            return reply.err(refused);
        }
        let Some(bus) = self.bus_of(service) else {
            return reply.err(CmdError::not_found(format!("no inbox service {service}")));
        };
        let conn = self.conn.clone();
        self.ctx.spawn(async move {
            match bridge::call_json(&conn, &bus, call.method, &call.args).await {
                Ok(answer) => reply.ok(shape(answer)),
                Err(why) => reply.err(failed(&why)),
            }
        });
    }

    fn search(&self, cmd: Cmd) {
        let key = arg_key(&cmd);
        let query = py::strip(&arg(&cmd, "query")).to_string();
        if query.is_empty() {
            return cmd.reply.ok(json!({"rows": [], "said": ""}));
        }
        let tz = self.tz.clone();
        let args = vec![key.chat.into(), query.clone().into(), FIND_MOST.into()];
        let call = ReadCall {
            method: "Search",
            args,
        };
        self.answer_shaped(cmd.reply, &key.service, call, move |answer| {
            found_rows(&answer, &query, now_s(), &tz)
        });
    }

    fn message_info(&self, cmd: Cmd) {
        let key = arg_key(&cmd);
        let message = arg(&cmd, "message");
        let conversation = self.conversations.get(&key);
        let group = conversation.map_or(key.chat.ends_with("@g.us"), |c| {
            py::truthy_opt(c.model.chat.get("group"))
        });
        let heard = match conversation.and_then(|c| c.model.message_kind(&message)) {
            Some("voice") => Heard::Voice,
            _ => Heard::Other,
        };
        let tz = self.tz.clone();
        let args = vec![key.chat.into(), message.into()];
        let call = ReadCall {
            method: "MessageInfo",
            args,
        };
        self.answer_shaped(cmd.reply, &key.service, call, move |answer| {
            info_sections(&answer, group, heard, now_s(), &tz)
        });
    }

    fn chat_info(&self, cmd: Cmd) {
        let key = arg_key(&cmd);
        if look::app_of(&key.service).availability {
            return self.chat_info_watched(cmd);
        }
        let known = self
            .conversations
            .get(&key)
            .map(|c| c.model.chat.clone())
            .unwrap_or_default();
        let tz = self.tz.clone();
        let args = vec![key.chat.into()];
        let call = ReadCall {
            method: "ChatInfo",
            args,
        };
        self.answer_shaped(cmd.reply, &key.service, call, move |answer| {
            let info = answer.as_object().cloned().unwrap_or_default();
            details(&info, &known, &tz)
        });
    }

    fn draft(&self, cmd: Cmd) {
        let key = arg_key(&cmd);
        let call = ReadCall {
            method: "Draft",
            args: vec![key.chat.into()],
        };
        self.answer_shaped(cmd.reply, &key.service, call, |draft| draft);
    }

    fn people(&self, cmd: Cmd) {
        let service = arg(&cmd, "service");
        let call = ReadCall {
            method: "People",
            args: vec![arg(&cmd, "query").into(), PEOPLE_MOST.into()],
        };
        self.answer_shaped(cmd.reply, &service, call, |answer| people_rows(&answer));
    }

    fn chat_names(&self) -> HashMap<(String, String), String> {
        let mut names = HashMap::new();
        for recent in &self.recent {
            for chat in &recent.chats {
                names.insert(
                    (recent.service.clone(), text(chat, "id").to_string()),
                    text(chat, "name").to_string(),
                );
            }
        }
        for (key, conversation) in &self.conversations {
            let name = text(&conversation.model.chat, "name");
            if !name.is_empty() {
                names.insert((key.service.clone(), key.chat.clone()), name.to_string());
            }
        }
        names
    }

    fn starred(&self, cmd: Cmd) {
        let services: Vec<(String, String)> = self
            .services()
            .iter()
            .filter(|s| s.state() == super::chats::CONNECTED)
            .map(|s| (s.name.clone(), s.bus.clone()))
            .collect();
        let mut names_by_service: HashMap<String, HashMap<String, String>> = HashMap::new();
        for ((service, chat), name) in self.chat_names() {
            names_by_service
                .entry(service)
                .or_default()
                .insert(chat, name);
        }
        let (conn, tz) = (self.conn.clone(), self.tz.clone());
        self.ctx.spawn(async move {
            let mut rows = Vec::new();
            for (service, bus) in services {
                let Ok(answer) =
                    bridge::call_json(&conn, &bus, "Starred", &[STARRED_MOST.into()]).await
                else {
                    continue;
                };
                let names = names_by_service.remove(&service).unwrap_or_default();
                rows.extend(starred_rows(&service, &answer, &names, now_s(), &tz));
            }
            cmd.reply.ok(json!({"rows": rows}));
        });
    }
}

#[cfg(test)]
mod goldens;
