use std::path::Path;
use std::time::Duration;

use super::activatable_app;
use super::bus_call::{self, CallError, Target};
use super::file_uri;
use crate::options::Profile;

pub const PATH: &str = "/org/freedesktop/FileManager1";
const LIVE_NAME: &str = "org.freedesktop.FileManager1";
const DEV_NAME: &str = "org.mars.DevFileManager1";
const INTERFACE: &str = "org.freedesktop.FileManager1";
const SHOW_ITEMS: &str = "ShowItems";
const ANSWER_WITHIN: Duration = Duration::from_secs(15);

#[derive(Debug)]
pub enum ShowError {
    NoFileManager,
    Failed(CallError),
}

#[must_use]
pub fn bus_name(profile: Profile) -> &'static str {
    match profile {
        Profile::Live => LIVE_NAME,
        Profile::Dev | Profile::Test => DEV_NAME,
    }
}

pub async fn show_item(name: &str, file: &Path, token: Option<&str>) -> Result<(), ShowError> {
    let session = activatable_app::session()
        .await
        .map_err(|error| ShowError::Failed(error.into()))?;
    let target = Target {
        service: name,
        path: PATH,
        interface: INTERFACE,
    };
    let items = [file_uri::uri_of_path(file)];
    let body = (&items[..], token.unwrap_or_default());
    bus_call::call_starting_service(session, &target, SHOW_ITEMS, &body, ANSWER_WITHIN)
        .await
        .map_err(|error| {
            if activatable_app::not_on_the_bus(&error) {
                ShowError::NoFileManager
            } else {
                ShowError::Failed(error)
            }
        })
}
