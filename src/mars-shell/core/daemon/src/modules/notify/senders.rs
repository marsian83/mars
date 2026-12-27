use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use jiff::ToSpan;
use jiff::civil::Date;
use serde_json::{Map, Value, json};

use super::origin::shortened;
use crate::util::atomic_file::{Link, write_atomically};
use crate::util::xdg;

const DAYS_COUNTED: i64 = 7;
const SENDERS_KEPT: usize = 500;
const LONGEST_ICON: usize = 1000;
const WRITTEN_WITHIN: Duration = Duration::from_mins(5);
const ONLY_THE_USERS: u32 = 0o600;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Sender {
    name: String,
    icon: String,
    by_day: BTreeMap<Date, u64>,
}

impl Sender {
    fn is_now(&mut self, sent: Sent<'_>) {
        self.name = shortened(sent.name);
        self.icon = Some(sent.icon)
            .filter(|icon| icon.len() <= LONGEST_ICON)
            .unwrap_or_default()
            .to_string();
    }

    fn this_week(&self) -> u64 {
        self.by_day.values().sum()
    }
}

#[derive(Clone, Copy)]
pub(super) struct Sent<'note> {
    pub(super) key: &'note str,
    pub(super) name: &'note str,
    pub(super) icon: &'note str,
}

pub(super) struct Listed<'senders> {
    pub(super) key: &'senders str,
    pub(super) name: &'senders str,
    pub(super) icon: &'senders str,
    pub(super) this_week: u64,
}

#[derive(Default)]
pub(super) struct Senders {
    by_key: BTreeMap<String, Sender>,
    write_by: Option<Instant>,
}

#[must_use]
pub(super) fn file() -> PathBuf {
    xdg::state().join("mars/notification-counts.json")
}

fn first_counted(today: Date) -> Date {
    today.saturating_sub((DAYS_COUNTED - 1).days())
}

impl Senders {
    #[must_use]
    pub(super) fn load(path: &Path) -> Senders {
        let saved = fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
        let by_key = saved
            .as_ref()
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter_map(|(key, saved)| Some((key.clone(), sender_in(saved)?)))
            .take(SENDERS_KEPT)
            .collect();
        Senders {
            by_key,
            write_by: None,
        }
    }

    pub(super) fn count(
        &mut self,
        sent: Sent<'_>,
        today: Date,
        now: Instant,
        has_a_choice: impl Fn(&str) -> bool,
    ) {
        if !self.makes_room_for(sent.key, has_a_choice) {
            return;
        }
        let sender = self.by_key.entry(sent.key.to_string()).or_default();
        sender.is_now(sent);
        *sender.by_day.entry(today).or_default() += 1;
        self.write_by.get_or_insert(now + WRITTEN_WITHIN);
    }

    #[must_use]
    pub(super) fn knows(&self, key: &str) -> bool {
        self.by_key.contains_key(key)
    }

    pub(super) fn list(&mut self, sent: Sent<'_>, has_a_choice: impl Fn(&str) -> bool) {
        if self.makes_room_for(sent.key, has_a_choice) {
            self.by_key
                .entry(sent.key.to_string())
                .or_default()
                .is_now(sent);
        }
    }

    fn makes_room_for(&mut self, key: &str, has_a_choice: impl Fn(&str) -> bool) -> bool {
        if self.knows(key) || self.by_key.len() < SENDERS_KEPT {
            return true;
        }
        let least_busy = self
            .by_key
            .iter()
            .filter(|(key, _)| !has_a_choice(key))
            .min_by_key(|(_, sender)| sender.this_week())
            .map(|(key, _)| key.clone());
        least_busy.is_some_and(|key| self.by_key.remove(&key).is_some())
    }

    pub(super) fn forget_old(&mut self, today: Date, has_a_choice: impl Fn(&str) -> bool) {
        let first = first_counted(today);
        self.by_key.retain(|key, sender| {
            sender.by_day.retain(|day, _| *day >= first);
            !sender.by_day.is_empty() || has_a_choice(key)
        });
    }

    #[must_use]
    pub(super) fn busiest_first(&self) -> Vec<Listed<'_>> {
        let mut listed: Vec<Listed<'_>> = self
            .by_key
            .iter()
            .map(|(key, sender)| Listed {
                key,
                name: &sender.name,
                icon: &sender.icon,
                this_week: sender.this_week(),
            })
            .collect();
        listed.sort_by(|a, b| {
            b.this_week
                .cmp(&a.this_week)
                .then_with(|| a.name.cmp(b.name))
        });
        listed
    }

    #[must_use]
    pub(super) fn write_by(&self) -> Option<Instant> {
        self.write_by
    }

    #[must_use]
    pub(super) fn text_to_write(&mut self) -> String {
        self.write_by = None;
        let all: Map<String, Value> = self
            .by_key
            .iter()
            .map(|(key, sender)| {
                let by_day: Map<String, Value> = sender
                    .by_day
                    .iter()
                    .map(|(day, count)| (day.to_string(), json!(count)))
                    .collect();
                let saved = json!({"name": sender.name, "icon": sender.icon, "days": by_day});
                (key.clone(), saved)
            })
            .collect();
        Value::Object(all).to_string()
    }
}

fn sender_in(saved: &Value) -> Option<Sender> {
    let by_day = saved["days"].as_object()?;
    Some(Sender {
        name: saved["name"].as_str()?.to_string(),
        icon: saved["icon"].as_str().unwrap_or_default().to_string(),
        by_day: by_day
            .iter()
            .filter_map(|(day, count)| Some((day.parse().ok()?, count.as_u64()?)))
            .collect(),
    })
}

pub(super) fn write(path: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::OpenOptions::new()
        .append(true)
        .create(true)
        .mode(ONLY_THE_USERS)
        .open(path)?;
    write_atomically(path, text.as_bytes(), Link::Replace)
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::os::unix::fs::PermissionsExt;
    use std::process;

    use super::*;

    const CHAT: Sent<'_> = Sent {
        key: "chat",
        name: "Chat",
        icon: "chat-icon",
    };
    const MAIL: Sent<'_> = Sent {
        key: "mail",
        name: "Mail",
        icon: "",
    };

    fn day(text: &str) -> Date {
        text.parse().expect("a day")
    }

    fn weeks(senders: &Senders) -> Vec<(String, u64)> {
        senders
            .busiest_first()
            .iter()
            .map(|listed| (listed.key.to_string(), listed.this_week))
            .collect()
    }

    #[test]
    fn the_busiest_app_comes_first_and_a_day_leaves_after_a_week() {
        let now = Instant::now();
        let mut senders = Senders::default();
        senders.count(CHAT, day("2027-03-01"), now, |_| false);
        for _ in 0..2 {
            senders.count(MAIL, day("2027-03-02"), now, |_| false);
        }
        assert_eq!(weeks(&senders), [("mail".into(), 2), ("chat".into(), 1)]);
        senders.forget_old(day("2027-03-07"), |_| false);
        assert_eq!(weeks(&senders).len(), 2);
        senders.forget_old(day("2027-03-08"), |_| false);
        assert_eq!(weeks(&senders), [("mail".into(), 2)]);
    }

    #[test]
    fn an_app_with_a_choice_stays_listed_without_notifications() {
        let mut senders = Senders::default();
        senders.count(CHAT, day("2027-03-01"), Instant::now(), |_| false);
        senders.forget_old(day("2027-04-01"), |key| key == "chat");
        assert_eq!(weeks(&senders), [("chat".into(), 0)]);
    }

    #[test]
    fn many_notifications_are_one_write_and_read_back() {
        let path = env::temp_dir().join(format!("mars-counts-{}/counts.json", process::id()));
        let start = Instant::now();
        let mut senders = Senders::default();
        for second in 0..200 {
            senders.count(
                CHAT,
                day("2027-03-01"),
                start + Duration::from_secs(second),
                |_| false,
            );
        }
        assert_eq!(senders.write_by(), Some(start + WRITTEN_WITHIN));
        write(&path, &senders.text_to_write()).expect("written");
        assert_eq!(senders.write_by(), None);
        assert_eq!(weeks(&Senders::load(&path)), [("chat".into(), 200)]);
        let mode = fs::metadata(&path).expect("the file").permissions().mode();
        assert_eq!(mode & 0o777, ONLY_THE_USERS);
        fs::write(&path, "{").expect("broken");
        assert!(weeks(&Senders::load(&path)).is_empty());
        fs::remove_dir_all(path.parent().expect("a folder")).expect("removed");
    }

    #[test]
    fn a_flood_of_names_does_not_grow_the_file_without_end() {
        let mut senders = Senders::default();
        for number in 0..SENDERS_KEPT + 10 {
            let key = format!("name:{number}");
            let sent = Sent {
                key: &key,
                name: &key,
                icon: "",
            };
            senders.count(sent, day("2027-03-01"), Instant::now(), |_| false);
        }
        assert_eq!(weeks(&senders).len(), SENDERS_KEPT);
        let known = weeks(&senders);
        let newest = format!("name:{}", SENDERS_KEPT + 9);
        assert!(
            known.iter().any(|(key, _)| *key == newest),
            "a new one is let in"
        );
        senders.count(CHAT, day("2027-03-01"), Instant::now(), |_| true);
        assert!(!senders.knows("chat"), "never at the cost of a choice");
    }

    #[test]
    fn a_clock_that_was_behind_keeps_the_days_after_it() {
        let mut senders = Senders::default();
        senders.count(CHAT, day("2027-03-05"), Instant::now(), |_| false);
        senders.forget_old(day("2020-01-01"), |_| false);
        assert_eq!(weeks(&senders), [("chat".into(), 1)]);
    }

    #[test]
    fn an_endless_icon_name_is_not_kept() {
        let icon = "i".repeat(LONGEST_ICON + 1);
        let mut senders = Senders::default();
        senders.list(
            Sent {
                icon: &icon,
                ..CHAT
            },
            |_| false,
        );
        assert_eq!(senders.busiest_first()[0].icon, "");
    }
}
