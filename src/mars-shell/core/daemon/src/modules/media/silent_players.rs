use std::collections::HashMap;
use std::time::Duration;

use tokio::time::{self, Instant};

const ANSWERS_WITHIN: Duration = Duration::from_secs(1);
const ASKED_AGAIN_AFTER: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(super) struct SilentPlayers {
    left_alone_until: HashMap<String, Instant>,
}

impl SilentPlayers {
    pub(super) async fn answer<T>(
        &mut self,
        instance: &str,
        question: impl Future<Output = T>,
    ) -> Option<T> {
        let left_alone_until = self.left_alone_until.get(instance);
        if left_alone_until.is_some_and(|until| Instant::now() < *until) {
            return None;
        }
        if let Ok(answer) = time::timeout(ANSWERS_WITHIN, question).await {
            return Some(answer);
        }
        log::info!("media: {instance} doesn't answer");
        self.left_alone_until
            .insert(instance.to_string(), Instant::now() + ASKED_AGAIN_AFTER);
        None
    }

    pub(super) fn forget(&mut self, instance: &str) {
        self.left_alone_until.remove(instance);
    }
}
