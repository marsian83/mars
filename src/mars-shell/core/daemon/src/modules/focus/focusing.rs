use std::collections::BTreeSet;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;
use std::time::Instant;

use serde_json::Value;
use tokio::fs;
use tokio::task;
use tokio::task::JoinError;
use tokio::time;

use super::boosts::Boosts;
use super::leftovers;
use super::user_manager::Boost;
use super::window::Window;
use crate::util::user_manager::UserManager;

const PROC: &str = "/proc";
const WORK_SLICE: &str = "app.slice";
const OFF_SWITCH: &str = "mars/focus-off";
const PUT_BACK_WITHIN: Duration = Duration::from_secs(2);

pub(super) struct Focusing {
    manager: UserManager,
    boosts: Boosts,
    boosted: BTreeSet<String>,
    window: Option<Window>,
    off_switch: PathBuf,
}

impl Focusing {
    pub(super) async fn start() -> anyhow::Result<Focusing> {
        let manager = UserManager::connect().await?;
        put_back_leftovers(&manager).await?;
        Ok(Focusing {
            manager,
            boosts: Boosts::default(),
            boosted: BTreeSet::new(),
            window: None,
            off_switch: mars_core_proto::paths::runtime_dir().join(OFF_SWITCH),
        })
    }

    #[must_use]
    pub(super) fn next_linger_end(&self) -> Option<Instant> {
        self.boosts.next_expiry()
    }

    pub(super) async fn window_changed(&mut self, active: Option<&Value>) -> Result<(), JoinError> {
        let pid = active
            .and_then(|window| window.get("pid")?.as_u64())
            .and_then(|pid| u32::try_from(pid).ok());
        let window = match pid {
            Some(pid) => {
                task::spawn_blocking(move || {
                    Window::of_process(Path::new(PROC), Path::new(leftovers::CGROUP_ROOT), pid)
                })
                .await?
            }
            None => None,
        };
        self.boosts
            .focus(window.as_ref().map(|window| &window.app), Instant::now());
        self.window = window;
        self.settle().await
    }

    pub(super) async fn settle(&mut self) -> Result<(), JoinError> {
        self.boosts.forget_expired(Instant::now());
        let switched_off = fs::try_exists(&self.off_switch).await.unwrap_or(false);
        if switched_off {
            self.boost_exactly(&BTreeSet::new()).await;
            return Ok(());
        }
        self.boost_exactly(&self.boosts.units()).await;
        self.move_other_programs_out().await
    }

    async fn boost_exactly(&mut self, wanted: &BTreeSet<String>) {
        let to_put_back: Vec<String> = self.boosted.difference(wanted).cloned().collect();
        for unit in to_put_back {
            self.boosted.remove(&unit);
            match self
                .manager
                .set_properties(&unit, Boost::Off.properties())
                .await
            {
                Ok(()) => log::info!("{unit}: boost ended"),
                Err(error) => log::debug!("{unit}: boost not put back: {error}"),
            }
        }
        let to_boost: Vec<String> = wanted.difference(&self.boosted).cloned().collect();
        for unit in to_boost {
            match self
                .manager
                .set_properties(&unit, Boost::On.properties())
                .await
            {
                Ok(()) => {
                    log::info!(
                        "{unit}: boosted, CPU weight {}, {} MiB kept in memory",
                        Boost::CPU_WEIGHT,
                        Boost::KEPT_IN_MEMORY >> 20
                    );
                    self.boosted.insert(unit);
                }
                Err(error) => log::warn!("{unit}: not boosted: {error}"),
            }
        }
    }

    async fn move_other_programs_out(&self) -> Result<(), JoinError> {
        let Some(window) = self.window.clone() else {
            return Ok(());
        };
        let app = window.app.clone();
        let pids =
            task::spawn_blocking(move || window.other_programs_in_its_app(Path::new(PROC))).await?;
        let Some(&first_pid) = pids.first() else {
            return Ok(());
        };
        let work_scope = app.work_scope(first_pid);
        match self
            .manager
            .start_scope(&work_scope, WORK_SLICE, &pids)
            .await
        {
            Ok(()) => log::info!("{}: moved {pids:?} out to {work_scope}", app.scope),
            Err(error) => log::debug!("{}: {pids:?} not moved out: {error}", app.scope),
        }
        Ok(())
    }
}

pub(super) async fn put_back_leftovers(manager: &UserManager) -> Result<(), JoinError> {
    let units =
        task::spawn_blocking(|| leftovers::boosted_units_under(&leftovers::apps_slice())).await?;
    for unit in units {
        match manager.set_properties(&unit, Boost::Off.properties()).await {
            Ok(()) => log::info!("{unit}: left over boost put back"),
            Err(error) => log::warn!("{unit}: left over boost not put back: {error}"),
        }
    }
    Ok(())
}

pub async fn put_back_before_exit() {
    let putting_back = async {
        let manager = UserManager::connect().await?;
        put_back_leftovers(&manager).await?;
        anyhow::Ok(())
    };
    match time::timeout(PUT_BACK_WITHIN, putting_back).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => log::warn!("boosts not put back: {error}"),
        Err(_) => log::warn!("boosts not put back within {PUT_BACK_WITHIN:?}"),
    }
}
