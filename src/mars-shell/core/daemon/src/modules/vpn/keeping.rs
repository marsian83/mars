use std::fs;
use std::future;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::json;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::error::VpnError;
use super::keeper::{Job, Keeper, Network, Traffic, Urgency};
use super::lookups;
use super::model::{self, Files, Paths};
use super::one_change::OneChange;
use super::route_events::Heard;
use super::route_events::{self, RouteEvents};
use super::state_file::{self, Changes};
use super::tunnel::{self, Started};
use crate::hub::{Follower, Hub};
use crate::module::Ctx;
use crate::util::{mono, now_s, sleep_until};

const WIFI_TOPIC: &str = "wifi.bar";
const URGENCY_NORMAL: i64 = 1;
const URGENCY_CRITICAL: i64 = 2;
const PROBES: [(&str, &str); 2] = [("-4", "1.1.1.1"), ("-6", "2606:4700:4700::1111")];
const COUNTERS: [&str; 4] = ["rx_bytes", "tx_bytes", "rx_packets", "tx_packets"];

pub(super) struct LiveNetwork {
    paths: Paths,
    hub: Hub,
}

fn log_failure(what: &str, outcome: Result<(), VpnError>) {
    if let Err(e) = outcome {
        log::info!("vpn: {what}: {e}");
    }
}

fn ip(args: &[&str]) -> Option<String> {
    let out = Command::new("ip")
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

impl Network for LiveNetwork {
    fn mono(&self) -> f64 {
        mono()
    }
    fn now(&self) -> f64 {
        now_s()
    }
    fn files(&mut self) -> Files {
        model::read(&self.paths)
    }
    fn current_wifi(&mut self) -> Option<String> {
        super::connected_ssid(&self.hub)
    }
    fn save_state(&mut self, changes: Changes) {
        if let Err(e) = state_file::save_state(&self.paths, changes) {
            log::warn!("vpn: vpn.json: {e}");
        }
    }
    fn connect(&mut self, name: &str, started: Started) -> Result<(), VpnError> {
        tunnel::connect(&self.paths, name, started)
    }
    fn connect_to(&mut self, key: &str, started: Started) -> Result<(), VpnError> {
        tunnel::connect_to(&self.paths, key, started)
    }
    fn disconnect(&mut self) -> Result<(), VpnError> {
        tunnel::disconnect(&self.paths)
    }
    fn restart(&mut self, name: &str) -> Result<(), VpnError> {
        tunnel::restart(name)
    }
    fn wg_error(&mut self, name: &str, fallback: VpnError) -> VpnError {
        tunnel::wg_error(name, fallback)
    }
    fn raise_killswitch(&mut self, name: &str) {
        log_failure("kill switch", tunnel::raise_killswitch(name));
    }
    fn lower_killswitches(&mut self) {
        log_failure("kill switch", tunnel::lower_killswitches(None));
    }
    fn switch_lan(&mut self, on: bool) {
        log_failure("local network", tunnel::switch_lan(on));
    }
    fn bypassed(&mut self, name: &str) -> bool {
        PROBES.iter().any(|(family, probe)| {
            let carries_everything = ip(&[
                family, "route", "show", "table", "all", "default", "dev", name,
            ])
            .is_some_and(|routes| !routes.trim().is_empty());
            if !carries_everything {
                return false;
            }
            ip(&[family, "route", "get", probe]).is_some_and(|via| {
                let line = format!("{} ", via.replace('\n', " "));
                !line.contains(&format!(" dev {name} "))
            })
        })
    }
    fn traffic(&mut self, name: &str) -> Traffic {
        let statistics = self.paths.net.join(name).join("statistics");
        let read = |counter: &str| {
            fs::read_to_string(statistics.join(counter))
                .ok()
                .and_then(|t| crate::util::py::int(&t))
        };
        match COUNTERS.map(read) {
            [Some(_), Some(_), Some(received), Some(sent)] => Traffic { received, sent },
            _ => Traffic::default(),
        }
    }
    fn notify(&mut self, title: &str, body: &str, icon: &str, urgency: Urgency) {
        let urgency = match urgency {
            Urgency::Normal => URGENCY_NORMAL,
            Urgency::Critical => URGENCY_CRITICAL,
        };
        self.hub.tell(
            "notify",
            "notify.post",
            json!({"app": "VPN", "summary": title, "body": body,
                   "said_to_others": {"summary": title}, "icon": icon,
                   "urgency": urgency, "key": "mars-vpn"}),
        );
    }
    fn log(&mut self, msg: &str) {
        log::info!("vpn: {msg}");
    }
}

pub(super) enum Wake {
    Links,
    Wifi,
    ExitLooked,
    Asked,
    Due,
    JobDone(Box<(Keeper, LiveNetwork)>),
}

pub(super) struct Keeping {
    idle: Option<(Keeper, LiveNetwork)>,
    running: Option<JoinHandle<(Keeper, LiveNetwork)>>,
    queued: Vec<Wake>,
    routes: Option<RouteEvents>,
    wifi: Follower,
    exit_urls: Vec<String>,
    exits_done: UnboundedSender<()>,
    exits_heard: UnboundedReceiver<()>,
    paths: Paths,
    one_change: OneChange,
}

fn instant_of(at: f64) -> Instant {
    Instant::now() + Duration::from_secs_f64((at - mono()).max(0.0))
}

async fn job_done(running: Option<&mut JoinHandle<(Keeper, LiveNetwork)>>) -> anyhow::Result<Wake> {
    match running {
        Some(job) => Ok(Wake::JobDone(Box::new(job.await?))),
        None => future::pending().await,
    }
}

impl Keeping {
    pub(super) fn if_acting(ctx: &Ctx, paths: &Paths, one_change: OneChange) -> Option<Keeping> {
        if ctx.acting().is_err() {
            log::info!("vpn: observing: no auto-connect, reconnects or exit lookups here");
            return None;
        }
        Some(Keeping::new(ctx, paths, one_change))
    }

    fn new(ctx: &Ctx, paths: &Paths, one_change: OneChange) -> Keeping {
        let routes = RouteEvents::open(Heard::LinksAndRules)
            .inspect_err(|e| {
                log::warn!("vpn: no route events ({e}): drops are seen by the timer only");
            })
            .ok();
        let (exits_done, exits_heard) = mpsc::unbounded_channel();
        let live = LiveNetwork {
            paths: paths.clone(),
            hub: ctx.hub.clone(),
        };
        let keeper = Keeper::new(mono(), super::connected_ssid(&ctx.hub));
        Keeping {
            idle: Some((keeper, live)),
            running: None,
            queued: Vec::new(),
            routes,
            wifi: ctx.hub.follow(&[WIFI_TOPIC]),
            exit_urls: lookups::exit_urls(&ctx.opts),
            exits_done,
            exits_heard,
            paths: paths.clone(),
            one_change,
        }
    }

    fn due(&self) -> Option<Instant> {
        let (keeper, _) = self.idle.as_ref()?;
        keeper.next_due().map(instant_of)
    }

    pub(super) async fn next(&mut self) -> anyhow::Result<Wake> {
        let due = self.due();
        tokio::select! {
            r = route_events::heard(self.routes.as_ref()) => r.map(|()| Wake::Links).map_err(Into::into),
            _ = self.wifi.changed_topics() => Ok(Wake::Wifi),
            Some(()) = self.exits_heard.recv() => Ok(Wake::ExitLooked),
            () = sleep_until(due) => Ok(Wake::Due),
            done = job_done(self.running.as_mut()) => done,
        }
    }

    pub(super) fn handle(&mut self, wake: Wake) {
        if let Wake::JobDone(done) = wake {
            self.running = None;
            self.idle = Some(*done);
            for queued in std::mem::take(&mut self.queued) {
                self.handle(queued);
            }
            self.look_up_exit_if_wanted();
            return;
        }
        let Some((keeper, _)) = self.idle.as_mut() else {
            self.queued.push(wake);
            return;
        };
        let now = mono();
        match wake {
            Wake::Links => keeper.links_changed(now),
            Wake::Wifi => keeper.wifi_changed(now),
            Wake::ExitLooked | Wake::Asked => keeper.later(Job::Check, now, Duration::ZERO),
            Wake::Due => self.run_due_jobs(),
            Wake::JobDone(_) => {}
        }
    }

    fn run_due_jobs(&mut self) {
        let Some((mut keeper, mut live)) = self.idle.take() else {
            return;
        };
        let one_change = self.one_change.clone();
        self.running = Some(tokio::task::spawn_blocking(move || {
            let _turn = one_change.wait_turn();
            keeper.run_due(&mut live);
            (keeper, live)
        }));
    }

    fn look_up_exit_if_wanted(&mut self) {
        let Some((keeper, _)) = self.idle.as_mut() else {
            return;
        };
        if !keeper.take_exit_lookup() || self.exit_urls.is_empty() {
            return;
        }
        let (paths, urls, done) = (
            self.paths.clone(),
            self.exit_urls.clone(),
            self.exits_done.clone(),
        );
        tokio::task::spawn_blocking(move || {
            if let Err(e) = lookups::remember_exit(&paths, &urls) {
                log::info!("vpn: where the internet sees you: {e}");
            }
            crate::util::send_if_listening(&done, ());
        });
    }
}
