use serde::{Deserialize, Serialize};

use super::showing::{Change, Showing};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum TryKey {
    Launcher,
    Overview,
    Lens,
    Shortcuts,
}

impl TryKey {
    pub(super) const ALL: [TryKey; 4] = [
        TryKey::Launcher,
        TryKey::Overview,
        TryKey::Lens,
        TryKey::Shortcuts,
    ];

    #[must_use]
    pub(super) const fn surface(self) -> Option<&'static str> {
        match self {
            TryKey::Launcher => Some("launcher"),
            TryKey::Overview => Some("overview"),
            TryKey::Lens => Some("lens"),
            TryKey::Shortcuts => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Trying {
    pub(super) key: TryKey,
    pub(super) opened: bool,
}

impl Trying {
    #[must_use]
    pub(super) fn asked(key: TryKey, showing: &Showing) -> Trying {
        Trying {
            key,
            opened: showing.shows(key),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TryStep {
    pub(super) trying: Option<Trying>,
    pub(super) tried: Option<TryKey>,
}

#[must_use]
pub(super) fn after_change(trying: Option<Trying>, welcome_open: bool, change: &Change) -> TryStep {
    match trying {
        Some(Trying { key, opened: false }) if change.opened.contains(&key) => TryStep {
            trying: Some(Trying { key, opened: true }),
            tried: Some(key),
        },
        Some(Trying { key, opened: true }) if change.closed.contains(&key) => TryStep {
            trying: None,
            tried: None,
        },
        None if welcome_open => {
            let opened_meanwhile = change.opened.first().copied();
            TryStep {
                trying: opened_meanwhile.map(|key| Trying { key, opened: true }),
                tried: opened_meanwhile,
            }
        }
        unchanged => TryStep {
            trying: unchanged,
            tried: None,
        },
    }
}
