use std::sync::Arc;

use zbus::fdo;

use super::inbox::Inbox;

/// A message's file on its way, shared by everyone who asks for it meanwhile: a second ask
/// (opened while it was fetched as it came, copied or saved while it is opened) waits for
/// the one download instead of starting its own into the same file. `stop` ends it for all.
pub(super) struct Landing {
    file: tokio::sync::OnceCell<Result<String, String>>,
    stop: tokio::sync::watch::Sender<bool>,
}

impl Default for Landing {
    fn default() -> Self {
        Self {
            file: tokio::sync::OnceCell::new(),
            stop: tokio::sync::watch::channel(false).0,
        }
    }
}

const STOPPED: &str = "stopped";

impl Inbox {
    /// The message's file, fetched once however many ask for it while it comes; `asked`
    /// when you opened it (see `Backend::media_asked`), and the first ask decides that.
    pub(super) async fn landed(
        &self,
        chat: &str,
        message: &str,
        asked: bool,
    ) -> fdo::Result<String> {
        let key = (chat.to_string(), message.to_string());
        let landing = self
            .landings
            .lock()
            .unwrap()
            .entry(key.clone())
            .or_default()
            .clone();
        let landed = landing
            .file
            .get_or_init(|| async {
                let mut stop = landing.stop.subscribe();
                let fetch = async {
                    if asked {
                        self.backend.media_asked(chat, message).await
                    } else {
                        self.backend.media(chat, message).await
                    }
                };
                tokio::select! {
                    fetched = fetch => fetched.map_err(|e| e.to_string()),
                    _ = stop.wait_for(|stopped| *stopped) => Err(STOPPED.to_string()),
                }
            })
            .await
            .clone();
        let mut landings = self.landings.lock().unwrap();
        if landings
            .get(&key)
            .is_some_and(|held| Arc::ptr_eq(held, &landing))
        {
            landings.remove(&key);
        }
        landed.map_err(fdo::Error::Failed)
    }

    pub(super) fn stop_landing(&self, chat: &str, message: &str) {
        let key = (chat.to_string(), message.to_string());
        if let Some(landing) = self.landings.lock().unwrap().get(&key) {
            landing.stop.send_replace(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    use anyhow::bail;

    use super::*;
    use crate::bus::backend::{Backend, Reply};
    use crate::bus::state::{Said, State};
    use crate::store::Store;

    struct Held(Arc<AtomicBool>);

    impl Drop for Held {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    struct Endless {
        dropped: Arc<AtomicBool>,
    }

    impl Backend for Endless {
        fn send<'a>(&'a self, _: &'a str, _: &'a str, _: &'a str) -> Reply<'a, String> {
            Box::pin(async { bail!("unexpected") })
        }
        fn send_file<'a>(&'a self, _: &'a str, _: &'a str, _: &'a str) -> Reply<'a, String> {
            Box::pin(async { bail!("unexpected") })
        }
        fn mark_read<'a>(&'a self, _: &'a str) -> Reply<'a, ()> {
            Box::pin(async { bail!("unexpected") })
        }
        fn picture(&self, _: &str) -> String {
            String::new()
        }
        fn media<'a>(&'a self, _: &'a str, _: &'a str) -> Reply<'a, String> {
            let held = Held(self.dropped.clone());
            Box::pin(async move {
                let _held = held;
                std::future::pending().await
            })
        }
        fn viewing(&self, _: &str) {}
        fn more_history<'a>(&'a self, _: &'a str) -> Reply<'a, ()> {
            Box::pin(async { Ok(()) })
        }
        fn logout(&self) -> Reply<'_, ()> {
            Box::pin(async { bail!("unexpected") })
        }
    }

    #[tokio::test]
    async fn a_stopped_fetch_answers_everyone_stopped_and_drops_the_download() {
        let dropped = Arc::new(AtomicBool::new(false));
        let said = Said {
            state: State::Starting,
            pairing_code: String::new(),
            account: String::new(),
            title: String::new(),
            picture: String::new(),
        };
        let inbox = Inbox {
            store: Arc::new(Store::in_memory().unwrap()),
            backend: Arc::new(Endless {
                dropped: dropped.clone(),
            }),
            said: Arc::new(Mutex::new(said)),
            landings: Mutex::default(),
        };
        let stop = async {
            tokio::task::yield_now().await;
            inbox.stop_landing("chat", "m1");
        };
        let (opened, shown, ()) = tokio::join!(
            inbox.landed("chat", "m1", true),
            inbox.landed("chat", "m1", false),
            stop
        );
        let stopped = |answer: fdo::Result<String>| matches!(answer, Err(fdo::Error::Failed(why)) if why == STOPPED);
        assert!(stopped(opened) && stopped(shown));
        assert!(dropped.load(Ordering::SeqCst));
        assert!(inbox.landings.lock().unwrap().is_empty());
    }
}
