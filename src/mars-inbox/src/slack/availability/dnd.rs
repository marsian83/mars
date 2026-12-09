use serde_json::Value;

#[derive(Debug, Clone, Default, PartialEq)]
pub(in crate::slack) struct Dnd {
    pub enabled: bool,
    pub from: i64,
    pub to: i64,
    pub snoozed_until: i64,
}

fn number(value: &Value, key: &str) -> i64 {
    value
        .get(key)
        .and_then(|v| v.as_i64().or_else(|| v.as_str()?.parse().ok()))
        .unwrap_or(0)
}

impl Dnd {
    pub(in crate::slack) fn of(value: &Value) -> Dnd {
        let flag = |key: &str| value.get(key).and_then(Value::as_bool).unwrap_or(false);
        Dnd {
            enabled: flag("dnd_enabled"),
            from: number(value, "next_dnd_start_ts"),
            to: number(value, "next_dnd_end_ts"),
            snoozed_until: if flag("snooze_enabled") {
                number(value, "snooze_endtime")
            } else {
                0
            },
        }
    }

    pub(in crate::slack) fn paused_until(&self, now: i64) -> i64 {
        let snoozed = if self.snoozed_until > now {
            self.snoozed_until
        } else {
            0
        };
        let scheduled = if self.enabled && self.from <= now && now < self.to {
            self.to
        } else {
            0
        };
        snoozed.max(scheduled)
    }

    pub(in crate::slack) fn scheduled_now(&self, now: i64) -> bool {
        self.enabled && self.from <= now && now < self.to
    }

    pub(super) fn next_change(&self, now: i64) -> Option<i64> {
        let schedule = if self.enabled {
            [self.from, self.to]
        } else {
            [0, 0]
        };
        schedule
            .into_iter()
            .chain([self.snoozed_until])
            .filter(|at| *at > now)
            .min()
    }
}
