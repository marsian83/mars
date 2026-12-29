use std::collections::HashSet;

use serde_json::{Value, json};

use super::holds::Hold;
use super::length::Length;
use super::note::Note;
use super::row::{row, row_without_its_words};
use super::runner::Runner;

pub(super) const TOPIC: &str = "notify";
pub(super) const LIST_TOPIC: &str = "notify.list";
pub(super) const TOASTS_TOPIC: &str = "notify.toasts";
pub(super) const CODE_TOPIC: &str = "notify.code";
pub(super) const APPS_TOPIC: &str = "notify.apps";

impl Runner {
    pub(super) fn publish(&mut self) {
        self.ctx.state(TOPIC, self.state());
        let others_see_the_screen = self.center.rules.holds.others_see_the_screen();
        self.ctx
            .state(CODE_TOPIC, self.latest_code.json(others_see_the_screen));
        let history = &self.center.history_newest_first;
        let kept: HashSet<u32> = history.iter().map(|note| note.id).collect();
        self.ctx.list(LIST_TOPIC, history.iter().map(row).collect());
        let toasts = self.center.shown().map(|toast| {
            if !toast.shows_words {
                row_without_its_words(&toast.note)
            } else if kept.contains(&toast.note.id) {
                json!({"id": toast.note.id.to_string()})
            } else {
                row(&toast.note)
            }
        });
        self.ctx.list(TOASTS_TOPIC, toasts.collect());
        self.publish_apps();
    }

    fn state(&self) -> Value {
        let holds = &self.center.rules.holds;
        let while_locked: Vec<&Note> = if holds.active().is_empty() {
            self.center.arrived_while_locked().collect()
        } else {
            Vec::new()
        };
        json!({
            "dnd": holds.dnd,
            "dnd_until": self.center.dnd_until,
            "dnd_for": self.center.dnd_for.map(Length::json),
            "dnd_from": self.dnd_from,
            "server": self.server.as_str(),
            "quiet": self.quiet(),
            "missed": self.center.unseen.missed(),
            "calls": self.center.rules.calls(),
            "while_sharing": holds.while_sharing,
            "night": holds.night.topic(),
            "while_locked": while_locked.len(),
            "while_locked_apps": apps_of(&while_locked),
        })
    }

    fn quiet(&self) -> Value {
        let holds = self.center.rules.holds.active();
        if holds.is_empty() {
            return Value::Null;
        }
        json!({
            "holds": holds.into_iter().map(Hold::name).collect::<Vec<_>>(),
            "night_ends": self.center.rules.holds.night_ends(),
            "waiting": self.center.unseen.waiting(),
        })
    }

    fn publish_apps(&mut self) {
        if !*self.apps_followed.borrow_and_update() {
            return;
        }
        let choices = &self.center.rules.choices;
        let today = self.wall_time().date();
        self.senders.forget_old(today, |key| choices.has(key));
        let rows = self.senders.busiest_first().into_iter().map(|listed| {
            let mut row = choices.of(listed.key).json();
            row["id"] = json!(listed.key);
            row["name"] = json!(listed.name);
            row["icon"] = json!(listed.icon);
            row["count"] = json!(listed.this_week);
            row
        });
        self.ctx.list(APPS_TOPIC, rows.collect());
    }
}

fn apps_of(notes: &[&Note]) -> Vec<Value> {
    let mut listed = HashSet::new();
    notes
        .iter()
        .filter(|note| listed.insert(note.origin.sender().map_or(&note.app, |app| &app.key)))
        .map(|note| json!({"name": note.app, "icon": note.theme_icon}))
        .collect()
}
