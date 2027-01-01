mod network;
mod portal;
mod status;
#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::env;
use std::fs;
use std::io;
use std::mem;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::time::Duration;
use std::time::Instant;
use std::time::SystemTime;

use mars_link_core::NodeHandle;
use mars_link_core::PairingUnavailable;
use mars_link_core::lock;
use tokio::sync::mpsc;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time;

use self::network::SetupNetwork;
use self::portal::Portal;
use self::portal::Sent;
use self::status::Closed;
pub(crate) use self::status::SetupStatus;
use crate::group_unit::hotspot_unit;
use crate::reach::Reach;
use crate::root_state;
use crate::root_state::GaveUpWith;
use crate::root_state::RootRun;
use crate::root_state::RunState;
use crate::systemd::Systemd;

const SETUP_OPEN_FOR: Duration = Duration::from_mins(10);
const ROOT_STATE: &str = "/run/mars-link-setup/state.json";
const SETUP_FILE: &str = "setup.json";
const APP_FILE: &str = "share/mars/link/mars-link.apk";
const PREFIX_KEY: &str = "MARS_PREFIX";
const DEFAULT_PREFIX: &str = "/usr";
const STATE_POLL: Duration = Duration::from_secs(1);
const UNIT_START_GRACE: Duration = Duration::from_secs(20);

#[derive(Debug, thiserror::Error)]
pub(crate) enum SetupUnavailable {
    #[error("the app isn't available on this laptop")]
    NoApp,
    #[error("setting up a phone needs this laptop's Wi-Fi")]
    NoRadio,
    #[error("the hotspot is on; turn it off to set up a phone")]
    HotspotOn,
    #[error("no free port for the setup page: {0}")]
    NoPort(io::Error),
    #[error("couldn't make the setup network: {0}")]
    Network(io::Error),
    #[error("couldn't open pairing: {0}")]
    Pairing(PairingUnavailable),
    #[error("couldn't start the setup network: {0}")]
    Unit(zbus::Error),
    #[error("mars-link is stopping")]
    Stopping,
}

pub(crate) struct SetupParts<'a> {
    pub(crate) node: NodeHandle,
    pub(crate) reach: Reach,
    pub(crate) systemd: Option<Systemd>,
    pub(crate) user: &'a str,
    pub(crate) laptop: watch::Receiver<String>,
    pub(crate) state_dir: &'a Path,
}

#[derive(Clone)]
pub(crate) struct Setup {
    shared: Arc<Shared>,
}

struct Shared {
    node: NodeHandle,
    reach: Reach,
    systemd: Option<Systemd>,
    unit: String,
    hotspot: String,
    user: String,
    laptop: watch::Receiver<String>,
    setup_file: PathBuf,
    app: PathBuf,
    status: watch::Sender<SetupStatus>,
    pairing_code: watch::Sender<Option<String>>,
    run: Mutex<Option<Run>>,
    ended: Mutex<Option<Ended>>,
    starting_or_ending: tokio::sync::Mutex<()>,
}

struct Ended {
    cancel_pairing: bool,
}

struct RunSoFar {
    started: Instant,
    asked_at: SystemTime,
    seen_root: bool,
    last_detail: String,
}

struct Run {
    known_devices: HashSet<String>,
    opened_pairing: bool,
    tasks: Vec<JoinHandle<()>>,
}

impl Drop for Run {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

impl Setup {
    pub(crate) async fn new(parts: SetupParts<'_>) -> Self {
        let setup = Self {
            shared: Arc::new(Shared {
                node: parts.node,
                reach: parts.reach,
                systemd: parts.systemd,
                unit: format!("mars-link-setup@{}.service", parts.user),
                hotspot: hotspot_unit(parts.user),
                user: parts.user.to_owned(),
                laptop: parts.laptop,
                setup_file: parts.state_dir.join(SETUP_FILE),
                app: app_path(),
                status: watch::Sender::new(SetupStatus::default()),
                pairing_code: watch::Sender::new(None),
                run: Mutex::new(None),
                ended: Mutex::new(None),
                starting_or_ending: tokio::sync::Mutex::new(()),
            }),
        };
        setup.clear_leftover().await;
        setup
    }

    pub(crate) fn status(&self) -> SetupStatus {
        self.shared.status.borrow().clone()
    }

    pub(crate) fn status_changes(&self) -> watch::Receiver<SetupStatus> {
        self.shared.status.subscribe()
    }

    pub(crate) async fn start(&self) -> Result<String, SetupUnavailable> {
        let _one_at_a_time = self.shared.starting_or_ending.lock().await;
        if self.run().is_some() {
            return self.pairing_code_for_setup().await.map(|(code, _)| code);
        }
        self.tear_down_ended().await;
        let app_bytes = app_size(&self.shared.app).ok_or(SetupUnavailable::NoApp)?;
        let systemd = self
            .shared
            .systemd
            .clone()
            .ok_or(SetupUnavailable::NoRadio)?;
        if systemd.is_up(&self.shared.hotspot).await {
            return Err(SetupUnavailable::HotspotOn);
        }
        let listener = portal::listener().map_err(SetupUnavailable::NoPort)?;
        let port = listener
            .local_addr()
            .map_err(SetupUnavailable::NoPort)?
            .port();
        let network = SetupNetwork::fresh().map_err(SetupUnavailable::Network)?;
        network
            .hand_to_root(&self.shared.setup_file, port)
            .map_err(SetupUnavailable::Network)?;
        let known_devices = self.device_keys().await?;
        let (code, opened_pairing) = self.pairing_code_for_setup().await?;
        let asked_at = SystemTime::now();
        let started = self
            .shared
            .reach
            .hand_over_to_setup(systemd.start(&self.shared.unit))
            .await;
        if let Err(error) = started {
            self.tear_down(opened_pairing).await;
            return Err(SetupUnavailable::Unit(error));
        }
        log::info!("the setup network is starting");
        let (sent_tx, sent) = mpsc::unbounded_channel();
        let portal = Portal {
            app: self.shared.app.clone(),
            laptop: self.shared.laptop.borrow().clone(),
            pairing_code: self.shared.pairing_code.subscribe(),
            sent: sent_tx,
        };
        let tasks = vec![
            tokio::spawn(portal::serve(listener, portal)),
            tokio::spawn(self.clone().watch(systemd, asked_at, sent)),
        ];
        let closes_at = SystemTime::now() + SETUP_OPEN_FOR;
        self.shared
            .status
            .send_replace(SetupStatus::starting(&network, app_bytes, closes_at));
        *self.run() = Some(Run {
            known_devices,
            opened_pairing,
            tasks,
        });
        Ok(code)
    }

    pub(crate) fn stop(&self) {
        self.finish(Closed::Stopped, String::new());
    }

    pub(crate) async fn shut_down(&self) {
        let _one_at_a_time = self.shared.starting_or_ending.lock().await;
        self.stop();
        self.tear_down_ended().await;
    }

    pub(crate) async fn devices_changed(&self) {
        let Some(known_devices) = self.run().as_ref().map(|run| run.known_devices.clone()) else {
            return;
        };
        let Ok(devices) = self.shared.node.devices().await else {
            return;
        };
        if devices
            .iter()
            .any(|device| !known_devices.contains(&device.key))
        {
            self.finish(Closed::Paired, String::new());
        }
    }

    pub(crate) fn pairing_opened(&self, code: String) {
        self.shared.pairing_code.send_replace(Some(code));
    }

    pub(crate) async fn pairing_ended(&self) -> Option<String> {
        if self.run().is_none() {
            self.shared.pairing_code.send_replace(None);
            return None;
        }
        self.shared.pairing_code.send_replace(None);
        match self.pairing_code_for_setup().await {
            Ok((code, _)) => {
                if let Some(run) = self.run().as_mut() {
                    run.opened_pairing = true;
                }
                Some(code)
            }
            Err(error) => {
                log::warn!("the setup network's pairing ended and couldn't open again: {error}");
                None
            }
        }
    }

    async fn pairing_code_for_setup(&self) -> Result<(String, bool), SetupUnavailable> {
        if let Some(code) = self.shared.pairing_code.borrow().clone() {
            return Ok((code, false));
        }
        let code = self
            .shared
            .node
            .start_pairing()
            .await
            .map_err(|_| SetupUnavailable::Stopping)?
            .map_err(SetupUnavailable::Pairing)?;
        self.shared.reach.open_for_pairing();
        self.pairing_opened(code.clone());
        Ok((code, true))
    }

    async fn device_keys(&self) -> Result<HashSet<String>, SetupUnavailable> {
        let devices = self
            .shared
            .node
            .devices()
            .await
            .map_err(|_| SetupUnavailable::Stopping)?;
        Ok(devices.into_iter().map(|device| device.key).collect())
    }

    async fn clear_leftover(&self) {
        fs::remove_file(&self.shared.setup_file).ok();
        let Some(systemd) = &self.shared.systemd else {
            return;
        };
        if let Err(error) = systemd.keep_loaded(&self.shared.unit).await {
            log::warn!(
                "a setup network that ends at once may be reported without its reason: {error}"
            );
        }
        if systemd.is_up(&self.shared.unit).await {
            log::info!("stopping a setup network left from before");
            if let Err(error) = systemd.stop(&self.shared.unit).await {
                log::warn!("the setup network left from before stays up: {error}");
            }
        }
    }

    async fn watch(
        self,
        systemd: Systemd,
        asked_at: SystemTime,
        mut sent: mpsc::UnboundedReceiver<Sent>,
    ) {
        let deadline = Instant::now() + SETUP_OPEN_FOR;
        let mut run = RunSoFar {
            started: Instant::now(),
            asked_at,
            seen_root: false,
            last_detail: String::new(),
        };
        let mut ticks = time::interval(STATE_POLL);
        loop {
            tokio::select! {
                () = time::sleep_until(deadline.into()) => {
                    return self.finish(Closed::TimeUp, String::new());
                }
                Some(progress) = sent.recv() => self.downloading(progress),
                _ = ticks.tick() => {
                    if let Some(why) = self.looked_again(&systemd, &mut run).await {
                        return self.finish(Closed::Failed, why);
                    }
                }
            }
        }
    }

    async fn looked_again(&self, systemd: &Systemd, run: &mut RunSoFar) -> Option<String> {
        let state_file = Path::new(ROOT_STATE);
        match root_state::read_since(state_file, &self.shared.user, run.asked_at) {
            Some(RootRun::GaveUp { reason }) => return Some(reason),
            Some(RootRun::Going(state)) => {
                run.seen_root = true;
                run.last_detail.clone_from(&state.detail);
                self.root_changed(&state);
            }
            None => {}
        }
        if systemd.is_up(&self.shared.unit).await {
            return None;
        }
        let ended = systemd
            .last_exit(&self.shared.unit)
            .await
            .inspect_err(|error| log::debug!("can't tell how the setup network ended: {error}"))
            .ok()
            .flatten()
            .filter(|exit| exit.started >= run.asked_at);
        let Some(exit) = ended else {
            let may_be_up = !run.seen_root && run.started.elapsed() < UNIT_START_GRACE;
            return (!may_be_up).then(|| mem::take(&mut run.last_detail));
        };
        let Some(gave_up) = GaveUpWith::from_exit_status(exit.status) else {
            return Some(mem::take(&mut run.last_detail));
        };
        Some(
            root_state::reason_since(state_file, &self.shared.user, exit.started)
                .unwrap_or_else(|| gave_up.unexplained().to_owned()),
        )
    }

    fn root_changed(&self, run: &RunState) {
        let on = run.is_on();
        self.shared.status.send_if_modified(|status| {
            let was_on = status.is_on();
            let phones_before = status.phones;
            let changed = status.network_changed(on, &run.detail, run.stations);
            if on && !was_on {
                log::info!("the setup network is up");
            }
            if status.phones > phones_before {
                log::info!("a phone joined the setup network");
            }
            changed
        });
    }

    fn downloading(&self, progress: Sent) {
        self.shared.status.send_if_modified(|status| {
            let finished = status.app_sent(progress.bytes, progress.total);
            if finished {
                log::info!("the app was downloaded");
            }
            true
        });
    }

    fn finish(&self, closed: Closed, detail: String) {
        let mut current = self.run();
        let Some(run) = current.take() else {
            return;
        };
        *lock(&self.shared.ended) = Some(Ended {
            cancel_pairing: run.opened_pairing && closed != Closed::Paired,
        });
        drop(current);
        log::info!("the setup network closed: {}", closed.as_str());
        self.shared
            .status
            .send_replace(SetupStatus::off(closed, detail));
        let setup = self.clone();
        tokio::spawn(async move {
            let _one_at_a_time = setup.shared.starting_or_ending.lock().await;
            setup.tear_down_ended().await;
        });
        drop(run);
    }

    async fn tear_down_ended(&self) {
        let ended = lock(&self.shared.ended).take();
        if let Some(Ended { cancel_pairing }) = ended {
            self.tear_down(cancel_pairing).await;
        }
    }

    async fn tear_down(&self, cancel_pairing: bool) {
        let shared = &self.shared;
        if cancel_pairing {
            shared.node.cancel_pairing().await.ok();
            shared.pairing_code.send_replace(None);
        }
        if let Some(systemd) = &shared.systemd
            && systemd.is_up(&shared.unit).await
            && let Err(error) = systemd.stop(&shared.unit).await
        {
            log::warn!("the setup network stays up: {error}");
        }
        fs::remove_file(&shared.setup_file).ok();
        shared.reach.take_back_from_setup().await;
    }

    fn run(&self) -> MutexGuard<'_, Option<Run>> {
        self.shared
            .run
            .lock()
            .expect("nothing panics while holding the setup run")
    }
}

pub(crate) fn app_path() -> PathBuf {
    env::var_os(PREFIX_KEY)
        .filter(|prefix| !prefix.is_empty())
        .map_or_else(|| PathBuf::from(DEFAULT_PREFIX), PathBuf::from)
        .join(APP_FILE)
}

fn app_size(app: &Path) -> Option<u64> {
    fs::metadata(app)
        .ok()
        .filter(|metadata| metadata.is_file() && metadata.len() > 0)
        .map(|metadata| metadata.len())
}
