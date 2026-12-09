use std::sync::Arc;
use std::sync::Mutex;
use std::sync::MutexGuard;

use mars_link_core::DeviceView;
use mars_link_core::LinkKind;
use mars_link_core::NodeHandle;
use mars_link_core::Stopped;
use mars_link_core::lock;
use mars_link_pointer::Board;
use mars_link_pointer::Display;
use mars_link_pointer::Event;
use mars_link_pointer::Rect;
use mars_link_pointer::Route;
use mars_link_pointer::Screen;
use mars_link_pointer::Units;
use mars_link_pointer::screen::Bounds;
use mars_link_pointer::screen::Fold;
use serde::Deserialize;
use serde::Serialize;
use zbus::zvariant::Type;

use crate::bluetooth::BluetoothRoute;
use crate::devices::Devices;
use crate::universal::Universal;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Type)]
pub(crate) struct Edges {
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) right: i32,
    pub(crate) bottom: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Type)]
pub(crate) struct FoldRow {
    pub(crate) line: String,
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) right: i32,
    pub(crate) bottom: i32,
    pub(crate) state: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Type)]
pub(crate) struct PointerRow {
    pub(crate) key: String,
    pub(crate) name: String,
    pub(crate) route: String,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) rotation: u32,
    pub(crate) width_mm: f64,
    pub(crate) height_mm: f64,
    pub(crate) corners: Vec<u32>,
    pub(crate) cutouts: Vec<Edges>,
    pub(crate) folds: Vec<FoldRow>,
    pub(crate) bluetooth: String,
    pub(crate) link: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BluetoothState {
    Off,
    Unpaired,
    Paired,
    Reachable,
}

impl BluetoothState {
    pub(crate) fn of(running: bool, paired: bool, reachable: bool) -> Self {
        match (running, paired, reachable) {
            (false, _, _) => BluetoothState::Off,
            (true, _, true) => BluetoothState::Reachable,
            (true, true, false) => BluetoothState::Paired,
            (true, false, false) => BluetoothState::Unpaired,
        }
    }

    pub(crate) fn word(self) -> &'static str {
        match self {
            BluetoothState::Off => "off",
            BluetoothState::Unpaired => "unpaired",
            BluetoothState::Paired => "paired",
            BluetoothState::Reachable => "reachable",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Type)]
pub(crate) struct PlaceRow {
    pub(crate) device: String,
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) width: i32,
    pub(crate) height: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Type)]
pub(crate) struct ScreenRow {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) rotation: u32,
    pub(crate) width_mm: f64,
    pub(crate) height_mm: f64,
    pub(crate) corners: Vec<u32>,
    pub(crate) cutouts: Vec<Edges>,
    pub(crate) folds: Vec<FoldRow>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub(crate) struct ScreenEntry {
    key: String,
    screen: ScreenRow,
}

#[derive(Clone)]
pub(crate) struct Pointers {
    board: Arc<Mutex<Board>>,
    devices: Devices,
    universal: Option<Universal>,
    bluetooth: Option<BluetoothRoute>,
}

impl Pointers {
    pub(crate) fn new(
        universal: Option<Universal>,
        bluetooth: Option<BluetoothRoute>,
        devices: &Devices,
    ) -> Self {
        let pointers = Pointers {
            board: Arc::default(),
            devices: devices.clone(),
            universal,
            bluetooth,
        };
        for (device, display) in devices.displays() {
            pointers.display_told(&device, display);
        }
        let forgetting = pointers.clone();
        devices.on_forget(move |device| forgetting.forget(device));
        pointers
    }

    pub(crate) fn bluetooth(&self) -> Option<&BluetoothRoute> {
        self.bluetooth.as_ref()
    }

    fn board(&self) -> MutexGuard<'_, Board> {
        lock(&self.board)
    }

    fn tell(&self, event: Event) {
        if let Some(universal) = &self.universal {
            universal.event(event);
        }
    }

    pub(crate) fn holder(&self) -> Option<String> {
        self.universal.as_ref().and_then(Universal::holder)
    }

    pub(crate) fn shared_with(&self, paired: Vec<String>) -> Vec<String> {
        let Some(sharing) = self.universal.as_ref().map(Universal::sharing) else {
            return Vec::new();
        };
        paired
            .into_iter()
            .filter(|device| sharing.with(device))
            .collect()
    }

    pub(crate) fn set_sharing(&self, device: &str, on: bool) {
        if let Some(universal) = &self.universal {
            universal.set_sharing(device, on);
        }
    }

    pub(crate) fn display_told(&self, device: &str, display: Display) {
        self.tell(Event::Display {
            device: device.to_owned(),
            display,
        });
    }

    fn screen_row(&self, device: &str) -> Option<ScreenRow> {
        let screen = self.devices.screen(device)?;
        let units = if self.board().displaying(device) {
            Units::ExtendedOutput
        } else {
            Units::Android
        };
        Some(screen_row(&screen, units))
    }

    pub(crate) fn screens(&self, paired: &[String]) -> Vec<ScreenEntry> {
        paired
            .iter()
            .filter_map(|key| {
                Some(ScreenEntry {
                    key: key.clone(),
                    screen: self.screen_row(key)?,
                })
            })
            .collect()
    }

    pub(crate) async fn rows(&self, node: &NodeHandle) -> Result<Vec<PointerRow>, Stopped> {
        Ok(node
            .devices()
            .await?
            .into_iter()
            .filter(DeviceView::is_linked)
            .filter_map(|device| {
                let screen = self.screen_row(&device.key)?;
                let route = route(
                    self.cable_reaches(&device.key),
                    self.bluetooth_reaches(&device.key),
                );
                Some(PointerRow {
                    route: Route::word(route).to_owned(),
                    bluetooth: self.bluetooth_state(&device.key).word().to_owned(),
                    link: device.link.map_or("", LinkKind::as_str).to_owned(),
                    key: device.key,
                    name: device.name,
                    width: screen.width,
                    height: screen.height,
                    rotation: screen.rotation,
                    width_mm: screen.width_mm,
                    height_mm: screen.height_mm,
                    corners: screen.corners,
                    cutouts: screen.cutouts,
                    folds: screen.folds,
                })
            })
            .collect())
    }

    pub(crate) fn place(&self, rows: Vec<PlaceRow>) {
        let places = rows
            .into_iter()
            .filter(|row| row.width > 0 && row.height > 0)
            .map(|row| {
                let place = Rect {
                    x: row.x,
                    y: row.y,
                    width: row.width,
                    height: row.height,
                };
                (row.device, place)
            });
        let places: Vec<(String, Rect)> = places.collect();
        let gone = self.board().set_places(places.clone());
        for device in gone {
            self.tell_place(&device);
        }
        for (device, _) in places {
            self.tell_place(&device);
        }
    }

    fn tell_place(&self, device: &str) {
        let (place, shown) = {
            let board = self.board();
            (board.pointer_place(device), board.shown(device))
        };
        self.tell(Event::Placed {
            device: device.to_owned(),
            place,
        });
        self.tell(Event::Shown {
            device: device.to_owned(),
            shown,
        });
    }

    pub(crate) fn other_places(&self, device: &str) -> Vec<Rect> {
        self.board().places_but(device)
    }

    pub(crate) fn display_and_place(&self, device: &str) -> (Option<Display>, Option<Rect>) {
        let display = self.devices.screen(device).map(|screen| screen.display);
        (display, self.board().place(device))
    }

    pub(crate) fn set_output(&self, device: &str, output: Option<Rect>) -> bool {
        let was_displaying = {
            let mut board = self.board();
            let was_displaying = board.displaying(device);
            if !board.set_output(device, output) {
                return false;
            }
            was_displaying
        };
        self.tell_place(device);
        was_displaying != output.is_some()
    }

    fn bluetooth_state(&self, device: &str) -> BluetoothState {
        match &self.bluetooth {
            None => BluetoothState::Off,
            Some(bluetooth) => {
                BluetoothState::of(true, bluetooth.paired(device), bluetooth.reachable(device))
            }
        }
    }

    fn cable_reaches(&self, device: &str) -> bool {
        self.universal
            .as_ref()
            .is_some_and(|universal| universal.takes_pointer_by_cable(device))
    }

    fn bluetooth_reaches(&self, device: &str) -> bool {
        self.bluetooth
            .as_ref()
            .is_some_and(|bluetooth| bluetooth.reachable(device))
    }

    pub(crate) fn forget(&self, device: &str) {
        if let Some(bluetooth) = &self.bluetooth {
            bluetooth.forget(device);
        }
        if let Some(universal) = &self.universal {
            universal.forget(device);
        }
        self.board().forget(device);
        self.tell(Event::LinkLost {
            device: device.to_owned(),
        });
        self.tell_place(device);
    }
}

fn route(cable: bool, bluetooth: bool) -> Option<Route> {
    if cable {
        Some(Route::Cable)
    } else if bluetooth {
        Some(Route::Bluetooth)
    } else {
        None
    }
}

fn edges(bounds: Bounds) -> Edges {
    Edges {
        left: bounds.left,
        top: bounds.top,
        right: bounds.right,
        bottom: bounds.bottom,
    }
}

fn fold_row(fold: Fold) -> FoldRow {
    FoldRow {
        line: fold.line.word().to_owned(),
        left: fold.bounds.left,
        top: fold.bounds.top,
        right: fold.bounds.right,
        bottom: fold.bounds.bottom,
        state: fold.state.word().to_owned(),
    }
}

pub(crate) fn screen_row(screen: &Screen, units: Units) -> ScreenRow {
    let scale = screen.display.scale(units);
    let (width, height) = screen.display.size(units);
    let (width_mm, height_mm) = screen.size_mm().unwrap_or_default();
    ScreenRow {
        width,
        height,
        rotation: screen.display.rotation(),
        width_mm,
        height_mm,
        corners: screen.corners_in(scale).map(Vec::from).unwrap_or_default(),
        cutouts: screen.cutouts_in(scale).into_iter().map(edges).collect(),
        folds: screen.folds_in(scale).into_iter().map(fold_row).collect(),
    }
}

#[cfg(test)]
mod tests;
