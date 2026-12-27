use std::time::Instant;

use serde_json::{Value, json};
use tokio::task;

use super::night::Night;
use super::origin::Sender;
use super::runner::Runner;
use super::senders::Sent;
use crate::args;
use crate::mailbox::CmdError;
use crate::modules::theme::settings_file::{
    Entry, NIGHT, NIGHT_DAYS, NIGHT_FROM, NIGHT_TO, NOTIFICATIONS, WHILE_SHARING,
};
use crate::modules::theme::trial::Mode;

type Answer = Result<Value, CmdError>;

impl Runner {
    pub(super) async fn choose_for_app(&mut self, args: &Value) -> Answer {
        let key = args::lenient_text(args, "key").unwrap_or_default();
        let out = self.center.choose(key, args, &self.wall_time())?;
        self.list_the_chosen();
        self.write_counts();
        self.apply(out).await;
        Ok(json!({}))
    }

    pub(super) fn list_the_chosen(&mut self) {
        let choices = &self.center.rules.choices;
        let unlisted: Vec<&String> = choices
            .keys()
            .filter(|key| !self.senders.knows(key))
            .collect();
        for key in unlisted {
            let seen = self
                .center
                .notes()
                .filter_map(|note| note.origin.sender())
                .find(|sender| sender.key == *key);
            let sender = seen.cloned().unwrap_or_else(|| Sender::known_by(key));
            let sent = Sent {
                key,
                name: &sender.name,
                icon: &sender.icon,
            };
            self.senders.list(sent, |key| choices.has(key));
        }
    }

    pub(super) async fn choose_quiet_times(&mut self, args: &Value) -> Answer {
        let mut entries = Vec::new();
        if let Some(asked) = args.get(WHILE_SHARING) {
            let on = asked
                .as_bool()
                .ok_or_else(|| CmdError::bad_request(format!("{WHILE_SHARING}: true or false")))?;
            entries.push((WHILE_SHARING, Entry::Flag(on)));
        }
        entries.extend(self.center.rules.holds.night.entries(args)?);
        if entries.is_empty() {
            return Err(CmdError::bad_request(format!(
                "one or more of {WHILE_SHARING}, {NIGHT}, {NIGHT_DAYS}, {NIGHT_FROM}, {NIGHT_TO}"
            )));
        }
        let files = self.settings.clone();
        let settings =
            task::spawn_blocking(move || files.written(Mode::Save, NOTIFICATIONS, &entries))
                .await
                .map_err(|error| CmdError::new("failed", error.to_string()))?
                .map_err(|error| CmdError::new("failed", error.to_string()))?;
        let now = self.wall_time();
        let holds = &mut self.center.rules.holds;
        holds.while_sharing = settings.notifications.while_sharing;
        holds.night = Night::saved(&settings.notifications);
        if args.get(NIGHT).is_some() {
            holds.take_nights_back();
        }
        holds.tell_time(&now);
        let out = self.center.quiet_times_changed(Instant::now());
        self.apply(out).await;
        Ok(json!({}))
    }

    pub(super) async fn turn_off_for_now(&mut self) -> Answer {
        let out = self.center.turn_off_for_now(Instant::now());
        self.apply(out).await;
        Ok(json!({}))
    }

    pub(super) fn count_from(&mut self, args: &Value) -> Answer {
        let text = |name: &str| args::lenient_text(args, name).unwrap_or_default();
        if text("key").is_empty() || text("name").is_empty() {
            return Err(CmdError::bad_request(
                "key and name: the app it came from".into(),
            ));
        }
        let sent = Sent {
            key: text("key"),
            name: text("name"),
            icon: text("icon"),
        };
        let today = self.wall_time().date();
        let choices = &self.center.rules.choices;
        self.senders
            .count(sent, today, Instant::now(), |key| choices.has(key));
        Ok(json!({}))
    }
}
