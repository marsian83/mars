use serde_json::Value;

use super::choice::PointerChoice;
use super::local::Collection;
use super::places::Places;
use super::runner::CATALOG_FOLDER;
use crate::mailbox::CmdError;
use crate::modules::theme::schemes;
use crate::modules::theme::settings_file::{Entry, PointerSetting};

#[must_use]
pub fn profile_choice(saved: &PointerSetting) -> Value {
    PointerChoice::from_setting(saved).as_json()
}

pub async fn profile_entries(choice: &Value) -> Result<Vec<(&'static str, Entry)>, CmdError> {
    let dir = schemes::source_dir().map(|theme| theme.join(CATALOG_FOLDER));
    let catalog = Collection::read(dir, Places::of_this_core().imports)
        .await
        .map_err(|error| CmdError::unavailable(error.to_string()))?
        .catalog;
    let pointer = PointerChoice::default().tried(choice, &catalog)?;
    if pointer.as_json() != *choice {
        return Err(CmdError::bad_request("Invalid profile pointer".into()));
    }
    Ok(pointer.entries())
}
