use tokio::sync::watch;

use super::super::device_places::DeviceKey;
use super::super::device_screen::DeviceScreen;
use super::super::device_screen::EdgesRow;
use super::super::device_screen::FoldRow;
use crate::modules::link::devices::Link;

pub(in crate::modules) type PointerRow = (
    String,
    String,
    String,
    u32,
    u32,
    u32,
    f64,
    f64,
    Vec<u32>,
    Vec<EdgesRow>,
    Vec<FoldRow>,
    String,
    String,
);
pub(in crate::modules) type DisplayRow = (String, bool, String, String);
pub(in crate::modules) type FaceRow = (String, Vec<String>, String);
pub(in crate::modules) type PlaceRow = (String, i32, i32, i32, i32);
pub(crate) type PlaceRows = watch::Sender<Option<Vec<PlaceRow>>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Display {
    pub key: DeviceKey,
    pub able: bool,
    pub state: String,
    pub detail: String,
}

impl Display {
    pub(super) fn from_row((key, able, state, detail): DisplayRow) -> Display {
        Display {
            key: DeviceKey(key),
            able,
            state,
            detail,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Face {
    pub key: DeviceKey,
    pub colours: Vec<String>,
    pub picture: String,
}

impl Face {
    pub(super) fn from_row((key, colours, picture): FaceRow) -> Face {
        Face {
            key: DeviceKey(key),
            colours,
            picture,
        }
    }
}

pub(crate) enum Seen {
    Pointers(Vec<Pointer>),
    Screens(Vec<KnownScreen>),
    Displays(Vec<Display>),
    Faces(Vec<Face>),
    BluetoothAudio(Vec<DeviceKey>),
    PointerSharing(Option<Vec<DeviceKey>>),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct KnownScreen {
    pub key: DeviceKey,
    pub screen: DeviceScreen,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Route {
    Cable,
    Bluetooth,
    NoInput,
}

impl Route {
    #[must_use]
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Route::Cable => "cable",
            Route::Bluetooth => "bluetooth",
            Route::NoInput => "",
        }
    }

    fn named(word: &str) -> Route {
        [Route::Cable, Route::Bluetooth]
            .into_iter()
            .find(|route| route.as_str() == word)
            .unwrap_or(Route::NoInput)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Bluetooth {
    Off,
    Unpaired,
    Paired,
    Reachable,
}

impl Bluetooth {
    fn named(word: &str) -> Bluetooth {
        [Bluetooth::Unpaired, Bluetooth::Paired, Bluetooth::Reachable]
            .into_iter()
            .find(|state| state.as_str() == word)
            .unwrap_or(Bluetooth::Off)
    }

    #[must_use]
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Bluetooth::Off => "off",
            Bluetooth::Unpaired => "unpaired",
            Bluetooth::Paired => "paired",
            Bluetooth::Reachable => "reachable",
        }
    }

    #[must_use]
    pub(crate) fn can_pair(self) -> bool {
        matches!(self, Bluetooth::Unpaired | Bluetooth::Paired)
    }

    #[must_use]
    pub(crate) fn is_paired(self) -> bool {
        matches!(self, Bluetooth::Paired | Bluetooth::Reachable)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Physical {
    pub width_mm: f64,
    pub height_mm: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Edges {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl From<EdgesRow> for Edges {
    fn from((left, top, right, bottom): EdgesRow) -> Edges {
        Edges {
            left,
            top,
            right,
            bottom,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Fold {
    pub line: String,
    pub edges: Edges,
    pub state: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Shape {
    pub physical: Option<Physical>,
    pub corners: Vec<u32>,
    pub cutouts: Vec<Edges>,
    pub folds: Vec<Fold>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pointer {
    pub key: DeviceKey,
    pub name: String,
    pub route: Route,
    pub bluetooth: Bluetooth,
    pub link: Link,
    pub screen: DeviceScreen,
}

impl Pointer {
    pub(super) fn from_row(row: PointerRow) -> Option<Pointer> {
        let (
            key,
            name,
            route,
            width,
            height,
            rotation,
            width_mm,
            height_mm,
            corners,
            cutouts,
            folds,
            bluetooth,
            link,
        ) = row;
        let screen = DeviceScreen::from_row((
            width, height, rotation, width_mm, height_mm, corners, cutouts, folds,
        ))?;
        Some(Pointer {
            key: DeviceKey(key),
            name,
            route: Route::named(&route),
            bluetooth: Bluetooth::named(&bluetooth),
            link: Link::named(&link),
            screen,
        })
    }
}
