use std::time::{Duration, Instant};

use log::warn;

use super::{Sl, scheduled, sync};
use crate::lock::lock;

const OPENED_PAGE: u32 = 30;
const SCHEDULED_AGAIN: Duration = Duration::from_secs(30);

impl Sl {
    pub(super) fn warm(&self, chat: &str) {
        if chat.is_empty() || chat.starts_with('~') || !lock(&self.warm).insert(chat.to_string()) {
            return;
        }
        let newest = self.store.newest(chat).map(|(id, _)| id);
        let latest = lock(&self.marks)
            .get(chat)
            .map(|(_, latest)| latest.clone())
            .unwrap_or_default();
        let behind = match &newest {
            None => true,
            Some(newest) => !latest.is_empty() && sync::later(&latest, newest),
        };
        if !behind {
            return;
        }
        let Ok(sl) = self.arc() else { return };
        let chat = chat.to_string();
        tokio::spawn(async move {
            match sync::history(&sl, &chat, None, newest.as_deref(), OPENED_PAGE).await {
                Ok(_) => {
                    if let Some(bus) = sl.bus.get() {
                        bus.history(&chat).await;
                    }
                }
                Err(e) => {
                    warn!("{chat}'s newest messages: {e:#}");
                    lock(&sl.warm).remove(&chat);
                }
            }
        });
    }

    pub(super) fn read_scheduled_again(&self) {
        {
            let mut read = lock(&self.scheduled_read);
            if read.is_some_and(|at| at.elapsed() < SCHEDULED_AGAIN) {
                return;
            }
            *read = Some(Instant::now());
        }
        let Ok(sl) = self.arc() else { return };
        tokio::spawn(async move {
            if let Err(e) = scheduled::refresh(&sl).await {
                warn!("scheduled messages: {e:#}");
            }
        });
    }
}
