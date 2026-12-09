use std::time::Duration;

use tokio::sync::watch;
use tokio::task;
use tokio::time::Instant;

use super::act::Activity;
use super::model;
use super::model::Files;
use super::model::Paths;
use crate::hub::Shown;
use crate::util::now_s;

const QUIET_TUNNEL_LOOK: Duration = Duration::from_secs(3);
const PANEL_CLOCK_TICK: Duration = Duration::from_secs(1);
const SILENT_EDGE_MARGIN: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SubPages {
    Listed,
    Empty,
}

impl SubPages {
    pub(super) fn wanted_by(shown: &Shown) -> SubPages {
        if shown.contains("vpn") || shown.contains("launcher") {
            SubPages::Listed
        } else {
            SubPages::Empty
        }
    }
}

pub(super) struct View {
    pub(super) files: Files,
    pub(super) now: f64,
}

impl View {
    pub(super) async fn read(paths: &Paths) -> View {
        let paths = paths.clone();
        let files = task::spawn_blocking(move || model::read(&paths))
            .await
            .unwrap_or_default();
        View {
            files,
            now: now_s(),
        }
    }

    pub(super) fn next_tick(&self, panel_shown: bool) -> Option<Instant> {
        let now = Instant::now();
        let quiet_tunnel = self.files.tunnel().is_some_and(|t| t.rx_packets == 0);
        let silent_edge = self.files.silent_edge(now_s()).map(|edge| {
            now + Duration::from_secs_f64((edge - now_s()).max(0.0)) + SILENT_EDGE_MARGIN
        });
        [
            panel_shown.then(|| now + PANEL_CLOCK_TICK),
            quiet_tunnel.then(|| now + QUIET_TUNNEL_LOOK),
            silent_edge,
        ]
        .into_iter()
        .flatten()
        .min()
    }
}

pub(super) fn next_look(
    reread_at: Option<Instant>,
    view: &View,
    panel_shown: bool,
    activity: &Activity,
) -> Option<Instant> {
    [
        reread_at,
        view.next_tick(panel_shown),
        activity.error_ends(),
    ]
    .into_iter()
    .flatten()
    .min()
}

pub(super) fn shown_now(shown_rx: &watch::Receiver<Shown>) -> (bool, SubPages) {
    let shown = shown_rx.borrow();
    (shown.contains("vpn"), SubPages::wanted_by(&shown))
}
