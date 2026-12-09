use std::collections::BTreeSet;
use std::future;
use std::path::PathBuf;

use tokio::task::JoinSet;

use super::control::{self, ControlError};
use crate::mailbox::Reply;

pub(super) enum Asked {
    Push(String),
    Select { camera: String, reply: Reply },
    OldSelection(String),
    Switch { reply: Reply },
}

pub(super) struct Answered {
    pub asked: Asked,
    pub answer: Result<String, ControlError>,
}

pub(super) struct Requests {
    socket: PathBuf,
    running: JoinSet<Answered>,
    pushing: BTreeSet<String>,
    pushed_again: BTreeSet<String>,
}

impl Requests {
    #[must_use]
    pub(super) fn new(socket: PathBuf) -> Requests {
        Requests {
            socket,
            running: JoinSet::new(),
            pushing: BTreeSet::new(),
            pushed_again: BTreeSet::new(),
        }
    }

    #[must_use]
    pub(super) fn is_pushing(&self, camera: &str) -> bool {
        self.pushing.contains(camera)
    }

    pub(super) fn push(&mut self, camera: &str, request: String) {
        if self.pushing.contains(camera) {
            self.pushed_again.insert(camera.to_string());
            return;
        }
        self.pushing.insert(camera.to_string());
        self.ask(Asked::Push(camera.to_string()), request);
    }

    pub(super) fn ask(&mut self, asked: Asked, request: String) {
        let socket = self.socket.clone();
        self.running.spawn(async move {
            let answer = control::asked(&socket, &request).await;
            Answered { asked, answer }
        });
    }

    #[must_use]
    pub(super) fn push_finished(&mut self, camera: &str) -> bool {
        self.pushing.remove(camera);
        self.pushed_again.remove(camera)
    }

    pub(super) async fn answered(&mut self) -> Answered {
        match self.running.join_next().await {
            Some(joined) => joined.expect("a control request never panics"),
            None => future::pending().await,
        }
    }
}
