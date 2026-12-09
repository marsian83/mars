use zbus::Connection;

use super::super::device_places::DeviceKey;
use super::super::device_screen::DeviceScreen;
use super::model::Display;
use super::model::Face;
use super::model::KnownScreen;
use super::model::PlaceRow;
use super::model::Pointer;
use crate::modules::link::service::Service;
use crate::util::bus_call::CallError;

pub(super) async fn pointers_now(service: &Service) -> Vec<Pointer> {
    match service.pointers().await {
        Ok(rows) => rows.into_iter().filter_map(Pointer::from_row).collect(),
        Err(error) => {
            log::debug!("arrangement: mars-link's Pointers: {error}");
            Vec::new()
        }
    }
}

pub(super) async fn screens_now(service: &Service) -> Vec<KnownScreen> {
    match service.screens().await {
        Ok(rows) => rows
            .into_iter()
            .filter_map(|(key, row)| {
                Some(KnownScreen {
                    key: DeviceKey(key),
                    screen: DeviceScreen::from_row(row)?,
                })
            })
            .collect(),
        Err(error) => {
            log::debug!("arrangement: mars-link's Screens: {error}");
            Vec::new()
        }
    }
}

pub(super) async fn displays_now(service: &Service) -> Vec<Display> {
    match service.displays().await {
        Ok(rows) => rows.into_iter().map(Display::from_row).collect(),
        Err(error) => {
            log::debug!("arrangement: mars-link's Displays: {error}");
            Vec::new()
        }
    }
}

pub(super) async fn faces_now(service: &Service) -> Vec<Face> {
    match service.faces().await {
        Ok(rows) => rows.into_iter().map(Face::from_row).collect(),
        Err(error) => {
            log::debug!("arrangement: mars-link's Faces: {error}");
            Vec::new()
        }
    }
}

pub(super) async fn bluetooth_audio_now(service: &Service) -> Vec<DeviceKey> {
    match service.bluetooth_audio().await {
        Ok(keys) => keys.into_iter().map(DeviceKey).collect(),
        Err(error) => {
            log::debug!("arrangement: mars-link's BluetoothAudio: {error}");
            Vec::new()
        }
    }
}

pub(super) async fn pointer_sharing_now(service: &Service) -> Option<Vec<DeviceKey>> {
    match service.pointer_sharing().await {
        Ok(keys) => Some(keys.into_iter().map(DeviceKey).collect()),
        Err(error) => {
            log::debug!("arrangement: mars-link's PointerSharing: {error}");
            None
        }
    }
}

pub(super) async fn place_pointers(service: &Service, rows: &[PlaceRow]) {
    if let Err(error) = service.place_pointers(rows).await {
        log::debug!("arrangement: mars-link's PlacePointers: {error}");
    }
}

pub(crate) async fn set_display(key: &str, on: bool) -> Result<(), CallError> {
    let connection = Connection::session().await?;
    Service::new(&connection).await?.set_display(key, on).await
}

pub(crate) async fn set_bluetooth_audio(key: &str, on: bool) -> Result<bool, CallError> {
    let connection = Connection::session().await?;
    Service::new(&connection)
        .await?
        .set_bluetooth_audio(key, on)
        .await
}

pub(crate) async fn set_pointer_sharing(key: &str, on: bool) -> Result<(), CallError> {
    let connection = Connection::session().await?;
    Service::new(&connection)
        .await?
        .set_pointer_sharing(key, on)
        .await
}

pub(crate) async fn pair_bluetooth(key: &str) -> Result<bool, CallError> {
    let connection = Connection::session().await?;
    Service::new(&connection).await?.pair_bluetooth(key).await
}
