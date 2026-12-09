mod act;
mod answer;
mod error;
#[cfg(test)]
mod goldens;
mod import;
mod importing;
mod keeper;
mod keeping;
mod lookups;
pub(super) mod model;
mod one_change;
mod page;
mod root_helper;
mod route_events;
mod sources;
mod state_file;
mod tunnel;
mod view;
mod warp;
mod watches;
mod work_dir;

use std::time::Duration;

use mars_core_proto::Kind;
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::module::BoxFuture;
use crate::module::Ctx;
use crate::module::DEFAULT_COMMAND_TIMEOUT;
use crate::module::Module;
use crate::util::sleep_until;
use act::Activity;
use answer::answer;
use keeping::Keeping;
use keeping::Wake;
use model::Paths;
use one_change::OneChange;
use page::connected_ssid;
use page::publish;
use sources::keep;
use sources::keeper_wake;
use sources::net_uevent;
use sources::open_uevents;
use view::View;
use view::next_look;
use view::shown_now;
use watches::Watches;

const SETTLE: Duration = Duration::from_millis(40);

const QUICK_VERBS: [&str; 5] = [
    "vpn.status",
    "vpn.auto",
    "vpn.auto_place",
    "vpn.trust",
    "vpn.untrust",
];

pub(super) struct Vpn;

impl Module for Vpn {
    fn id(&self) -> &'static str {
        "vpn"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            ("vpn".into(), Kind::State),
            ("vpn.places".into(), Kind::List),
            ("vpn.servers".into(), Kind::List),
        ]
    }

    fn timeout(&self, verb: &str) -> Option<Duration> {
        QUICK_VERBS
            .contains(&verb)
            .then_some(DEFAULT_COMMAND_TIMEOUT)
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move { run(ctx).await })
    }
}

async fn run(ctx: Ctx) -> anyhow::Result<()> {
    let paths = Paths::from_env();
    let mut watches = Watches::new(&paths)?;
    let uevents = open_uevents();
    let mut shown_rx = ctx.shown();
    let (mut panel_shown, mut sub_pages) = shown_now(&shown_rx);
    let (finished_tx, mut finished) = mpsc::unbounded_channel();
    let one_change = OneChange::default();
    let mut activity = Activity::new(finished_tx, one_change.clone());
    let mut view = View::read(&paths).await;
    publish(&ctx, &view, sub_pages, &activity);
    let mut keeping = Keeping::if_acting(&ctx, &paths, one_change);
    let mut reread_at: Option<Instant> = None;
    let mut rewatch_at = watches.next_rewatch();
    loop {
        let look_at = next_look(reread_at, &view, panel_shown, &activity);
        tokio::select! {
            events = watches.inotify.events() => {
                if watches.touch_read_files(&events?, &paths) {
                    reread_at.get_or_insert(Instant::now() + SETTLE);
                }
            }
            uevent = net_uevent(uevents.as_ref()) => {
                uevent?;
                reread_at.get_or_insert(Instant::now() + SETTLE);
            }
            () = sleep_until(look_at) => {
                reread_at = None;
                activity.forget_old_error(Instant::now());
                view = View::read(&paths).await;
                publish(&ctx, &view, sub_pages, &activity);
            }
            () = sleep_until(rewatch_at) => {
                rewatch_at = watches.rewatch(&paths);
                reread_at.get_or_insert(Instant::now());
            }
            changed = shown_rx.changed() => {
                changed?;
                let now = shown_now(&shown_rx);
                if now != (panel_shown, sub_pages) {
                    (panel_shown, sub_pages) = now;
                    reread_at = Some(Instant::now());
                }
            }
            cmd = ctx.cmd() => {
                answer(&ctx, &paths, &view, &mut activity, cmd).await;
                publish(&ctx, &view, sub_pages, &activity);
            }
            wake = keeper_wake(keeping.as_mut()) => keep(keeping.as_mut(), wake?),
            Some(done) = finished.recv() => {
                keep(keeping.as_mut(), Wake::Asked);
                let (reply, answer) = activity.finished(&ctx, done);
                view = View::read(&paths).await;
                publish(&ctx, &view, sub_pages, &activity);
                reply.send(answer);
            }
        }
    }
}
