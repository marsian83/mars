use std::time::Duration;

use tokio::time::Instant;

use super::Watcher;
use super::jump;
use super::jump::ACTIVE_TOPIC;
use super::popup::InView;
use super::session::Session;
use super::watcher::STEP_SETTLE;

pub(super) const SESSION_TOPIC: &str = "session";
const LOOKED_AT_AFTER: Duration = Duration::from_secs(1);

impl Watcher {
    pub(super) fn look(&mut self) {
        let chat = self.find_chat_in_front();
        let title = (self.core_topics.get(ACTIVE_TOPIC)).map(|active| {
            let name = jump::without_mark(jump::window_title(active));
            (active["window"].clone(), name.to_string())
        });
        let matters = self.chat_in_front.is_some() || self.list.iter().any(Session::needs_you);
        let maybe_a_new_name = chat.is_none() && title != self.title_in_front;
        if maybe_a_new_name && matters {
            self.step_at.get_or_insert(Instant::now() + STEP_SETTLE);
        }
        if chat != self.chat_in_front {
            self.looked_at = None;
            self.looked_at_due = chat.is_some().then(|| Instant::now() + LOOKED_AT_AFTER);
            self.chat_in_front = chat;
        }
        self.title_in_front = title;
        self.notice_asks();
    }

    pub(super) async fn looked_long_enough(&mut self) {
        let Some(id) = self.chat_in_front.clone() else {
            return;
        };
        let read: Vec<(String, f64)> = self
            .list
            .iter()
            .filter(|s| s.id == id && s.unseen)
            .map(|s| (s.id.clone(), s.since))
            .collect();
        self.looked_at = Some(id);
        if read.is_empty() {
            self.notice_asks();
            return;
        }
        if let Err(error) = self.remember_seen(read).await {
            log::warn!("claude: remembering the chat you looked at: {error:#}");
        }
        self.publish().await;
    }

    pub(super) fn notice_asks(&mut self) {
        let active = self.core_topics.get(ACTIVE_TOPIC);
        let fullscreen = active.is_some_and(jump::is_fullscreen);
        self.popup.notice(&self.list, |session| {
            if self.panel_open || self.looked_at.as_ref() == Some(&session.id) {
                InView::LookedAt
            } else if self.chat_in_front.as_ref() == Some(&session.id) {
                InView::InFront
            } else if fullscreen {
                InView::BehindFullscreen
            } else {
                InView::Elsewhere
            }
        });
        self.publish_popup();
    }

    fn find_chat_in_front(&self) -> Option<String> {
        let locked =
            (self.core_topics.get(SESSION_TOPIC)).is_some_and(|session| session["locked"] == true);
        if locked {
            return None;
        }
        let active = self.core_topics.get(ACTIVE_TOPIC)?;
        jump::in_front(&self.list, &self.last_tails, active, &self.paths.home)
            .map(|session| session.id.clone())
    }
}
