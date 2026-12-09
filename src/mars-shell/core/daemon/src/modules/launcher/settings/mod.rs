mod bluetooth;
mod display;
mod inbox;
mod media;
mod notifications;
mod panels;
mod power;
mod session;
mod sound;
mod sources;
mod toggle;
mod vpn;
mod welcome;
mod wifi;

#[cfg(test)]
pub(super) use bluetooth::bt_kind;
pub(super) use power::py_title;
pub(super) use sources::Bluetooth;
pub(super) use sources::Chat;
pub(super) use sources::Device;
pub(super) use sources::Media;
pub(super) use sources::Network;
pub(super) use sources::Power;
pub(super) use sources::Sink;
pub(super) use sources::Sound;
pub(super) use sources::Sources;
pub(super) use sources::Vpn;
pub(super) use sources::VpnPlace;
pub(super) use sources::Wifi;

use super::things::Thing;

const ONE_OF_MANY: f64 = 0.9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Source {
    Wifi,
    Bluetooth,
    Sound,
    Display,
    Vpn,
    Power,
    Notifications,
    Media,
    Session,
    Inbox,
    Panels,
    Welcome,
}

const SOURCE_ORDER: [Source; 12] = [
    Source::Wifi,
    Source::Bluetooth,
    Source::Sound,
    Source::Display,
    Source::Vpn,
    Source::Power,
    Source::Notifications,
    Source::Media,
    Source::Session,
    Source::Inbox,
    Source::Panels,
    Source::Welcome,
];

pub(super) const SOURCES: usize = SOURCE_ORDER.len();

impl Source {
    #[must_use]
    pub(super) const fn index(self) -> usize {
        self as usize
    }

    fn things(self, sources: &dyn Sources) -> Vec<Thing> {
        match self {
            Source::Wifi => wifi::things(sources),
            Source::Bluetooth => bluetooth::things(sources),
            Source::Sound => sound::things(sources),
            Source::Display => display::things(sources),
            Source::Vpn => vpn::things(sources),
            Source::Power => power::things(sources),
            Source::Notifications => notifications::things(sources),
            Source::Media => media::things(sources),
            Source::Session => session::things(),
            Source::Inbox => inbox::things(sources),
            Source::Panels => panels::things(),
            Source::Welcome => welcome::things(sources),
        }
    }
}

#[must_use]
pub(super) fn source(index: usize, sources: &dyn Sources) -> Vec<Thing> {
    SOURCE_ORDER
        .get(index)
        .map_or_else(Vec::new, |source| source.things(sources))
}

#[cfg(test)]
pub(super) fn things(sources: &dyn Sources) -> Vec<Thing> {
    SOURCE_ORDER
        .iter()
        .flat_map(|source| source.things(sources))
        .filter(|thing| thing.key != panels::ACTIVITY_KEY)
        .collect()
}
