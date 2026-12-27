use std::collections::HashMap;
use std::time::{Duration, Instant};

const ONE_APP_EVERY: Duration = Duration::from_secs(10);
const ANY_APP_EVERY: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct SoundLimit {
    last_by_app: HashMap<String, Instant>,
}

impl SoundLimit {
    pub(super) fn allows(&mut self, key: &str, now: Instant) -> bool {
        self.last_by_app
            .retain(|_, sounded| now.saturating_duration_since(*sounded) < ONE_APP_EVERY);
        let any_just_sounded = self
            .last_by_app
            .values()
            .any(|sounded| now.saturating_duration_since(*sounded) < ANY_APP_EVERY);
        if any_just_sounded || self.last_by_app.contains_key(key) {
            return false;
        }
        self.last_by_app.insert(key.to_string(), now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_app_sounds_every_ten_seconds_however_much_it_sends() {
        let start = Instant::now();
        let mut limit = SoundLimit::default();
        let sounded: Vec<u64> = (0..=20)
            .filter(|second| limit.allows("chat", start + Duration::from_secs(*second)))
            .collect();
        assert_eq!(sounded, [0, 10, 20]);
    }

    #[test]
    fn many_apps_at_once_make_one_sound() {
        let start = Instant::now();
        let mut limit = SoundLimit::default();
        assert!(limit.allows("chat", start));
        assert!(!limit.allows("mail", start + Duration::from_millis(900)));
        assert!(limit.allows("mail", start + Duration::from_secs(1)));
    }
}
