use std::future;
use std::io;

use crate::util;
use crate::util::installed_package;
use crate::util::state_file_watch::StateFileWatch;

const PACMAN_LOCK: &str = "db.lck";

pub(super) struct Transactions {
    lock: Option<StateFileWatch>,
}

impl Transactions {
    #[must_use]
    pub(super) fn watched() -> Transactions {
        let folder = installed_package::pacman_database(&util::system_root());
        let lock = StateFileWatch::new(folder, PACMAN_LOCK)
            .inspect_err(|error| log::info!("gamemode: not watching pacman's lock: {error}"))
            .ok();
        Transactions { lock }
    }

    pub(super) async fn ended(&mut self) -> io::Result<()> {
        let Some(lock) = self.lock.as_mut() else {
            return future::pending().await;
        };
        loop {
            lock.changed().await?;
            if !lock.path().exists() {
                return Ok(());
            }
        }
    }
}
