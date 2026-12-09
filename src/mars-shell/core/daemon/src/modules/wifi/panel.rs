use std::time::Duration;

use tokio::time::Instant;

use crate::hub::Shown;

const LINK_REFRESH_MAIN: Duration = Duration::from_secs(6);
const LINK_REFRESH_DETAILS: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Panel {
    Hidden,
    Main,
    Details,
    Hotspot,
}

impl Panel {
    pub(super) fn from_shown(shown: &Shown) -> Panel {
        if shown.contains("wifi.details") {
            Panel::Details
        } else if shown.contains("wifi.hotspot") {
            Panel::Hotspot
        } else if shown.contains("wifi") {
            Panel::Main
        } else {
            Panel::Hidden
        }
    }

    pub(super) fn link_refresh(self) -> Option<Duration> {
        match self {
            Panel::Hidden => None,
            Panel::Main => Some(LINK_REFRESH_MAIN),
            Panel::Details | Panel::Hotspot => Some(LINK_REFRESH_DETAILS),
        }
    }
}

pub(super) enum LinkRefresh {
    Keep,
    Stop,
    Now,
}

impl LinkRefresh {
    pub(super) fn next_link(self, planned: Option<Instant>) -> Option<Instant> {
        match self {
            LinkRefresh::Keep => planned,
            LinkRefresh::Stop => None,
            LinkRefresh::Now => Some(Instant::now()),
        }
    }
}
