use std::fs::File;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::time::Duration;

use rustix::fs::FlockOperation;
use rustix::io::Errno;
use serde_json::json;
use tokio::task;
use tokio::task::JoinError;
use tokio::time::Instant;

use super::choices::Installed;
use crate::mailbox::Cmd;
use crate::module::Ctx;
use crate::util;
use crate::util::atomic_file::Link;
use crate::util::atomic_file::write_atomically;
use crate::util::xdg;

pub(super) const ANSWERED: &str = "gamemode.ge_offer_answered";
const STORE_LOCK: &str = "/run/mars-store/lock";
const ASK_AGAIN_AFTER: Duration = Duration::from_secs(30);
const APP: &str = "Games";
const ICON: &str = "applications-games";
const KEY: &str = "gamemode:ge-offer";
const SUMMARY: &str = "Add GE-Proton?";
const BODY: &str = "Many Windows games run better on it. Settings > Games can install it.";
const OPEN_ACTION: &str = "default";
const OPEN_LABEL: &str = "Open game settings";
const SETTINGS_PAGE: &str = "game";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Offer {
    Post,
    AfterTheStore,
    Nothing,
}

#[derive(Clone, Copy, Debug)]
struct Circumstances {
    offered_before: bool,
    store_busy: bool,
}

#[derive(Default)]
pub(super) struct GeOffer {
    ask_again_at: Option<Instant>,
}

impl GeOffer {
    pub(super) async fn consider(
        &mut self,
        ctx: &Ctx,
        installed: Installed,
    ) -> Result<(), JoinError> {
        self.ask_again_at = None;
        if !ge_proton_missing(installed) {
            return Ok(());
        }
        let circumstances = task::spawn_blocking(Circumstances::now).await?;
        match offer(installed, circumstances) {
            Offer::Post => post(ctx),
            Offer::AfterTheStore => self.ask_again_at = Some(Instant::now() + ASK_AGAIN_AFTER),
            Offer::Nothing => {}
        }
        Ok(())
    }

    pub(super) async fn ask_again(&self) {
        util::sleep_until(self.ask_again_at).await;
    }
}

impl Circumstances {
    fn now() -> Circumstances {
        Circumstances {
            offered_before: offered_path().exists(),
            store_busy: store_busy(),
        }
    }
}

fn ge_proton_missing(installed: Installed) -> bool {
    installed.steam && !installed.upscaler
}

fn offer(installed: Installed, circumstances: Circumstances) -> Offer {
    if !ge_proton_missing(installed) || circumstances.offered_before {
        Offer::Nothing
    } else if circumstances.store_busy {
        Offer::AfterTheStore
    } else {
        Offer::Post
    }
}

fn offered_path() -> PathBuf {
    xdg::state().join("mars/ge-proton-offered")
}

fn store_busy() -> bool {
    let lock = match File::open(STORE_LOCK) {
        Ok(lock) => lock,
        Err(error) => {
            if error.kind() != ErrorKind::NotFound {
                log::info!("gamemode: {STORE_LOCK}: {error}");
            }
            return false;
        }
    };
    rustix::fs::flock(&lock, FlockOperation::NonBlockingLockShared) == Err(Errno::AGAIN)
}

fn post(ctx: &Ctx) {
    if ctx.acting().is_err() {
        log::info!("gamemode (observing): would notify {SUMMARY}");
        return;
    }
    let posted = ctx.hub.tell(
        "notify",
        "notify.post",
        json!({"app": APP, "summary": SUMMARY, "body": BODY, "icon": ICON, "key": KEY,
               "actions": [[OPEN_ACTION, OPEN_LABEL]], "answer_to": ANSWERED}),
    );
    if !posted {
        log::info!("gamemode: no notifications here to offer GE-Proton");
        return;
    }
    if let Err(error) = write_atomically(&offered_path(), b"", Link::Replace) {
        log::warn!("gamemode: remembering the GE-Proton offer: {error}");
    }
}

pub(super) fn answer(ctx: &Ctx, cmd: Cmd) {
    ctx.hub
        .tell("settings", "settings.open", json!({"page": SETTINGS_PAGE}));
    cmd.reply.ok(json!({}));
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEAM_ONLY: Installed = Installed {
        steam: true,
        upscaler: false,
        overlay: false,
    };

    fn circumstances(offered_before: bool, store_busy: bool) -> Circumstances {
        Circumstances {
            offered_before,
            store_busy,
        }
    }

    #[test]
    fn steam_without_ge_proton_is_offered_it_once() {
        assert_eq!(offer(STEAM_ONLY, circumstances(false, false)), Offer::Post);
        assert_eq!(
            offer(STEAM_ONLY, circumstances(true, false)),
            Offer::Nothing
        );
    }

    #[test]
    fn the_offer_waits_while_the_store_works() {
        assert_eq!(
            offer(STEAM_ONLY, circumstances(false, true)),
            Offer::AfterTheStore
        );
        assert_eq!(offer(STEAM_ONLY, circumstances(true, true)), Offer::Nothing);
    }

    #[test]
    fn nothing_is_offered_without_steam_or_with_ge_proton_there() {
        let no_steam = Installed {
            steam: false,
            ..STEAM_ONLY
        };
        let both = Installed {
            upscaler: true,
            ..STEAM_ONLY
        };
        for installed in [no_steam, both] {
            for (offered_before, store_busy) in [(false, false), (false, true)] {
                let now = circumstances(offered_before, store_busy);
                assert_eq!(offer(installed, now), Offer::Nothing, "{installed:?}");
            }
        }
    }
}
