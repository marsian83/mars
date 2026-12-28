mod accessory;
mod app_log;
mod bluetooth;
mod bluetooth_channel;
mod bluetooth_turn;
mod bus;
mod cable;
mod calls;
mod cameras;
mod claim_watch;
mod clipboard;
mod desktop_in_front;
mod desktop_notice;
mod device_info;
mod devices;
mod direct_group;
mod displays;
mod faces;
mod features;
mod files;
mod group_check;
mod group_state;
mod group_unit;
mod hash;
mod hold_release;
mod laptop_name;
mod marker;
mod media;
mod network_events;
mod notifications;
mod open_url;
mod packet;
mod pairing_request;
mod path_watch;
mod phone_book;
mod phone_numbers;
mod pointers;
mod preferences;
mod presses;
mod reach;
mod readable_fd;
mod rings;
mod root_state;
mod send_command;
mod setup;
mod single_instance;
mod sound;
mod state_files;
mod station_watch;
mod systemd;
mod text;
mod universal;

use std::env;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Context;
use mars_link_core::Node;
use mars_link_core::NodeConfig;
use mars_link_core::NodeHandle;
use mars_link_proto::DirectGroup;
use tokio::signal::unix::SignalKind;
use tokio::signal::unix::signal;
use tokio::sync::mpsc;
use tokio::sync::watch;

use crate::bus::BUS_NAME;
use crate::bus::LinkService;
use crate::bus::OBJECT_PATH;
use crate::calls::CallParts;
use crate::calls::Calls;
use crate::cameras::Cameras;
use crate::clipboard::Clipboard;
use crate::desktop_notice::Notifier;
use crate::devices::Devices;
use crate::displays::Displays;
use crate::features::FeatureParts;
use crate::features::Features;
use crate::files::FileTransfers;
use crate::group_unit::GroupUnit;
use crate::laptop_name::LaptopName;
use crate::marker::Marker;
use crate::media::Media;
use crate::network_events::NetworkEvents;
use crate::notifications::Notifications;
use crate::phone_book::PhoneBook;
use crate::pointers::Pointers;
use crate::preferences::Preferences;
use crate::reach::Reach;
use crate::rings::Rings;
use crate::setup::Setup;
use crate::setup::SetupParts;
use crate::sound::Sound;
use crate::systemd::Systemd;

const LONGEST_BETWEEN_ROUNDS: Duration = Duration::from_secs(30);
const PLUGGED_QUEUE: usize = 4;
const STATE_DIR: &str = ".local/state/mars-link";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Radios {
    On,
    Off,
}

impl Radios {
    pub(crate) fn on(self) -> bool {
        self == Self::On
    }
}

struct Options {
    state_dir: PathBuf,
    radios: Radios,
}

struct Following {
    woken: mpsc::Receiver<()>,
    marker: Option<Marker>,
}

impl Following {
    fn spawn(self, reach: Reach, node: NodeHandle) -> tokio::task::JoinHandle<()> {
        tokio::spawn(reach::follow(reach, node, self.marker, self.woken))
    }
}

fn main() -> anyhow::Result<()> {
    if env::args().nth(1).as_deref() == Some(send_command::COMMAND) {
        send_command::run(env::args().skip(2).collect());
    }
    if env::args().nth(1).as_deref() == Some(mars_link_audio::node::COMMAND) {
        std::process::exit(mars_link_audio::node::run(env::args().skip(1)));
    }
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let options = options()?;
    let _only = single_instance::claim(&options.state_dir)?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(run(options))
}

fn options() -> anyhow::Result<Options> {
    let mut arguments = env::args().skip(1);
    if let Some(flag) = arguments.next() {
        anyhow::ensure!(flag == "--state", "usage: mars-link [--state DIR]");
        let state_dir = arguments
            .next()
            .map(PathBuf::from)
            .context("--state needs a folder")?;
        return Ok(Options {
            state_dir,
            radios: Radios::Off,
        });
    }
    let home = env::var_os("HOME").context("HOME is not set")?;
    Ok(Options {
        state_dir: PathBuf::from(home).join(STATE_DIR),
        radios: Radios::On,
    })
}

#[expect(
    clippy::too_many_lines,
    reason = "the start-up wiring reads best in one place, in the order things start"
)]
async fn run(options: Options) -> anyhow::Result<()> {
    let Options { state_dir, radios } = options;
    let name = LaptopName::read();
    let (node, handle, notices) = Node::start(NodeConfig {
        state_dir: state_dir.clone(),
        name: name.now(),
        direct_group: own_direct_group(radios, &state_dir),
        longest_between_rounds: LONGEST_BETWEEN_ROUNDS,
    })?;
    let system = system_bus(radios).await;
    let preferences = Preferences::load(&state_dir);
    let (reach, setup, following) = reach_and_setup(
        system.clone(),
        &handle,
        name.changes(),
        &state_dir,
        preferences.clone(),
    )
    .await;
    let universal = radios.on().then(|| universal::start(&state_dir)).flatten();
    let shared = universal.as_ref().map(|running| running.universal.clone());
    let bluetooth = bluetooth::start(shared.is_some(), system.as_ref(), &handle, &state_dir).await;
    let devices = Devices::load(&state_dir);
    let pointers = Pointers::new(shared.clone(), bluetooth.clone(), &devices);
    let (files, file_events) = FileTransfers::new(handle.clone(), &devices, preferences.clone());
    let clipboard = watched_clipboard(radios, &handle, &devices, &files, preferences.clone());
    let (displays, displaying) =
        Displays::start(handle.clone(), pointers.clone(), radios, &devices);
    let (sound, sounding) = Sound::start(handle.clone(), radios, &state_dir, &devices);
    let (cameras, filming) = Cameras::start(handle.clone(), radios, &state_dir, &devices);
    let rings = Rings::default();
    let bus = claim_bus(LinkService {
        node: handle.clone(),
        reach: reach.clone(),
        setup: setup.clone(),
        pointers: pointers.clone(),
        files: files.clone(),
        displays: displays.clone(),
        sound: sound.clone(),
        cameras: cameras.clone(),
        devices: devices.clone(),
        preferences,
        rings: rings.clone(),
    })
    .await?;
    let _displays = displaying.run(bus.clone());
    let _sound = sounding.run(bus.clone());
    let _cameras = filming.run(bus.clone());
    let notifier = Notifier::new(&bus).await;
    let _file_transfers = tokio::spawn(files.clone().follow(
        bus.clone(),
        notifier.clone(),
        file_events,
        clipboard.clone(),
    ));
    let _group_signalling = tokio::spawn(bus::signal_group(
        bus.clone(),
        reach.group_state().changes(),
    ));
    let _setup_signalling = tokio::spawn(bus::signal_setup(bus.clone(), setup.status_changes()));
    universal::signal_moves(shared.as_ref(), &bus);
    bluetooth::follow(bluetooth.as_ref(), &bus, shared.clone());
    let media = Media::spawn(bus.clone(), handle.clone(), &devices);
    let notifications =
        Notifications::start(bus.clone(), handle.clone(), &devices, &state_dir, radios);
    let phone_book = PhoneBook::start(handle.clone(), &devices, &state_dir);
    let calls = Calls::start(
        CallParts {
            bus: bus.clone(),
            node: handle.clone(),
            notifier: notifier.clone(),
            bluetooth: bluetooth.clone(),
            book: phone_book.clone(),
        },
        &devices,
    );
    let calls_stopping = calls.clone();
    let (plugged, on_plugged) = mpsc::channel(PLUGGED_QUEUE);
    let features = Features::new(FeatureParts {
        node: handle.clone(),
        plugged,
        media,
        clipboard,
        pointers,
        files,
        displays: displays.clone(),
        sound: sound.clone(),
        cameras,
        devices: devices.clone(),
        notifier,
        notifications,
        calls,
        phone_book,
        reach: reach.clone(),
        rings,
    });
    let _signalling = tokio::spawn(bus::signal_notices(
        bus,
        notices,
        features,
        reach.clone(),
        setup.clone(),
    ));
    let _radios = following.map(|following| following.spawn(reach.clone(), handle.clone()));
    let cables = cable::watch(handle.clone(), state_dir, on_plugged, shared, devices);
    let _cables = radios.on().then(|| tokio::spawn(cables));
    let _bluetooth_turn = radios.on().then(|| {
        tokio::spawn(bluetooth_turn::follow(
            desktop_in_front::watch(system.clone()),
            handle.clone(),
            bluetooth.clone(),
        ))
    });
    let _naming = system.map(|system| tokio::spawn(name.follow(system, handle.clone())));
    let _watching = tokio::spawn(forward_network_changes(handle));
    run_until_stopped(node).await?;
    tokio::join!(
        displays.shut_down(),
        sound.shut_down(),
        calls_stopping.shut_down(),
        async {
            if let Some(bluetooth) = &bluetooth {
                bluetooth.let_go().await;
            }
        }
    );
    universal::stop(universal).await;
    setup.shut_down().await;
    reach.shut_down().await;
    Ok(())
}

fn own_direct_group(radios: Radios, state_dir: &Path) -> Option<DirectGroup> {
    if !radios.on() {
        return None;
    }
    direct_group::load_or_create(state_dir)
        .inspect_err(|error| log::error!("no direct Wi-Fi group: {error}"))
        .ok()
}

async fn run_until_stopped(node: Node) -> anyhow::Result<()> {
    let mut terminate = signal(SignalKind::terminate())?;
    tokio::select! {
        () = node.run() => {}
        stopped = tokio::signal::ctrl_c() => stopped?,
        _ = terminate.recv() => {}
    }
    Ok(())
}

async fn reach_and_setup(
    system: Option<zbus::Connection>,
    node: &NodeHandle,
    laptop: watch::Receiver<String>,
    state_dir: &Path,
    preferences: Preferences,
) -> (Reach, Setup, Option<Following>) {
    let user = user_name();
    let group = system.clone().map(|system| GroupUnit::new(system, &user));
    let (reach, woken) = Reach::new(group, &user, preferences);
    let following = match &system {
        Some(system) => Some(Following {
            woken,
            marker: marker(system.clone(), node).await,
        }),
        None => None,
    };
    let setup = Setup::new(SetupParts {
        node: node.clone(),
        reach: reach.clone(),
        systemd: system.map(Systemd::new),
        user: &user,
        laptop,
        state_dir,
    })
    .await;
    (reach, setup, following)
}

async fn marker(system: zbus::Connection, node: &NodeHandle) -> Option<Marker> {
    Marker::new(system, node.presence_id().to_string())
        .await
        .inspect_err(|error| log::warn!("no Bluetooth marker: {error}"))
        .ok()
}

fn watched_clipboard(
    radios: Radios,
    node: &NodeHandle,
    devices: &Devices,
    files: &FileTransfers,
    preferences: Preferences,
) -> Option<Clipboard> {
    radios.on().then(|| {
        Clipboard::start(
            node.clone(),
            devices.clone(),
            files.transfers(),
            preferences,
        )
    })
}

async fn claim_bus(service: LinkService) -> anyhow::Result<zbus::Connection> {
    zbus::connection::Builder::session()?
        .name(BUS_NAME)?
        .serve_at(OBJECT_PATH, service)?
        .build()
        .await
        .context("claiming org.mars.Link on the session bus (is mars-link already running?)")
}

async fn system_bus(radios: Radios) -> Option<zbus::Connection> {
    if !radios.on() {
        return None;
    }
    zbus::Connection::system()
        .await
        .inspect_err(|error| log::error!("no system bus, so no direct group or marker: {error}"))
        .ok()
}

async fn forward_network_changes(node: NodeHandle) {
    let watch = match NetworkEvents::open() {
        Ok(watch) => watch,
        Err(error) => {
            log::error!("can't watch network addresses: {error}");
            return;
        }
    };
    while watch.changed().await.is_ok() {
        if node.networks_changed().await.is_err() {
            return;
        }
    }
}

fn user_name() -> String {
    nix::unistd::User::from_uid(nix::unistd::getuid())
        .ok()
        .flatten()
        .map_or_else(|| "nobody".to_owned(), |user| user.name)
}
