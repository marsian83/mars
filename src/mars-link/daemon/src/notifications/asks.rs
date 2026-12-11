use std::collections::HashMap;
use std::time::Duration;
use std::time::Instant;

use super::icons::IconName;

const ASK_AGAIN_AFTER: Duration = Duration::from_secs(30);
const MOST_ASKS: usize = 256;
const GIVE_UP_AFTER: Duration = Duration::from_mins(10);

pub(crate) struct Waiting {
    pub(crate) device: String,
    pub(crate) key: String,
}

#[derive(Default)]
struct Ask {
    asked: HashMap<String, Instant>,
    notes: Vec<Waiting>,
}

impl Ask {
    fn newest(&self) -> Option<Instant> {
        self.asked.values().max().copied()
    }

    fn drop_device(&mut self, device: &str) {
        self.asked.remove(device);
        self.notes.retain(|waiting| waiting.device != device);
    }
}

#[derive(Default)]
pub(crate) struct IconAsks {
    waiting: HashMap<IconName, Ask>,
}

impl IconAsks {
    pub(crate) fn ask(&mut self, name: &IconName, device: &str, key: &str, now: Instant) -> bool {
        self.waiting.retain(|_, ask| {
            ask.newest()
                .is_some_and(|newest| now.duration_since(newest) < GIVE_UP_AFTER)
        });
        if self.waiting.len() >= MOST_ASKS && !self.waiting.contains_key(name) {
            return false;
        }
        let ask = self.waiting.entry(name.clone()).or_default();
        if !ask
            .notes
            .iter()
            .any(|waiting| waiting.device == device && waiting.key == key)
        {
            ask.notes.push(Waiting {
                device: device.to_owned(),
                key: key.to_owned(),
            });
        }
        let answer_due = ask
            .newest()
            .is_some_and(|newest| now.duration_since(newest) < ASK_AGAIN_AFTER);
        if answer_due {
            return false;
        }
        ask.asked.insert(device.to_owned(), now);
        true
    }

    pub(crate) fn was_asked(&self, name: &IconName, device: &str) -> bool {
        self.waiting
            .get(name)
            .is_some_and(|ask| ask.asked.contains_key(device))
    }

    pub(crate) fn refused(&mut self, name: &IconName, device: &str) {
        if let Some(ask) = self.waiting.get_mut(name) {
            ask.drop_device(device);
            if ask.asked.is_empty() {
                self.waiting.remove(name);
            }
        }
    }

    pub(crate) fn arrived(&mut self, name: &IconName) -> Vec<Waiting> {
        self.waiting
            .remove(name)
            .map(|ask| ask.notes)
            .unwrap_or_default()
    }

    pub(crate) fn drop_device(&mut self, device: &str) {
        self.waiting.retain(|_, ask| {
            ask.drop_device(device);
            !ask.asked.is_empty()
        });
    }

    pub(crate) fn clear(&mut self) {
        self.waiting.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLET: &str = "tablet";
    const PHONE: &str = "phone";

    fn chat() -> IconName {
        IconName {
            app: "org.example.chat".to_owned(),
            hash: "0123456789abcdef".to_owned(),
        }
    }

    fn keys(waiting: &[Waiting]) -> Vec<(&str, &str)> {
        waiting
            .iter()
            .map(|waiting| (waiting.device.as_str(), waiting.key.as_str()))
            .collect()
    }

    #[test]
    fn an_icon_is_asked_once_until_the_ask_goes_stale() {
        let mut asks = IconAsks::default();
        let start = Instant::now();
        assert!(asks.ask(&chat(), TABLET, "a", start));
        assert!(!asks.ask(&chat(), TABLET, "b", start + Duration::from_secs(1)));
        assert!(!asks.ask(&chat(), PHONE, "c", start + Duration::from_secs(2)));
        assert!(asks.ask(&chat(), PHONE, "c", start + ASK_AGAIN_AFTER));
        assert!(asks.was_asked(&chat(), TABLET) && asks.was_asked(&chat(), PHONE));
        assert_eq!(
            keys(&asks.arrived(&chat())),
            [(TABLET, "a"), (TABLET, "b"), (PHONE, "c")]
        );
        assert!(!asks.was_asked(&chat(), TABLET));
    }

    #[test]
    fn linking_again_allows_a_new_ask() {
        let mut asks = IconAsks::default();
        let start = Instant::now();
        assert!(asks.ask(&chat(), TABLET, "a", start));
        asks.drop_device(TABLET);
        assert!(!asks.was_asked(&chat(), TABLET));
        assert!(asks.ask(&chat(), TABLET, "a", start + Duration::from_secs(1)));
    }

    #[test]
    fn a_refusal_drops_the_waiting_entry() {
        let mut asks = IconAsks::default();
        let start = Instant::now();
        asks.ask(&chat(), TABLET, "a", start);
        asks.refused(&chat(), TABLET);
        assert!(asks.waiting.is_empty());
        assert!(asks.ask(&chat(), TABLET, "a", start + Duration::from_secs(1)));
    }

    #[test]
    fn forgetting_a_device_leaves_no_empty_entry() {
        let mut asks = IconAsks::default();
        let start = Instant::now();
        asks.ask(&chat(), TABLET, "a", start);
        asks.ask(&chat(), PHONE, "b", start);
        asks.drop_device(TABLET);
        assert!(asks.waiting.is_empty());
    }

    #[test]
    fn an_unanswered_ask_is_given_up() {
        let mut asks = IconAsks::default();
        let start = Instant::now();
        asks.ask(&chat(), TABLET, "a", start);
        let other = IconName {
            app: "org.example.mail".to_owned(),
            hash: "fedcba9876543210".to_owned(),
        };
        asks.ask(&other, TABLET, "b", start + GIVE_UP_AFTER);
        assert!(!asks.was_asked(&chat(), TABLET));
        assert!(asks.was_asked(&other, TABLET));
    }
}
