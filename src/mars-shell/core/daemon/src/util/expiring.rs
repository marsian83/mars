use std::time::Duration;

use tokio::time::Instant;

#[derive(Clone, Debug)]
pub struct Expiring {
    pub text: String,
    pub until: Instant,
}

impl Expiring {
    #[must_use]
    pub fn lasting(text: String, lasts: Duration) -> Expiring {
        Expiring {
            text,
            until: Instant::now() + lasts,
        }
    }

    #[must_use]
    pub fn is_live(&self, now: Instant) -> bool {
        self.until > now
    }
}
