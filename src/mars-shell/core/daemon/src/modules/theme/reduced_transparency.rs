use serde_json::json;

use super::settings_file::ACCESSIBILITY_REDUCE_TRANSPARENCY;
use crate::mailbox::CmdError;
use crate::module::Ctx;

pub const TOLD_TO_WINDOWS: &str = "windows.transparency";
pub const TOLD_TO_APPS: &str = "apps.transparency";

pub async fn given_up(ctx: &Ctx) -> Result<(), CmdError> {
    ctx.hub
        .ask(
            "accessibility.set",
            json!({ ACCESSIBILITY_REDUCE_TRANSPARENCY: false }),
        )
        .await
        .map_err(|_| CmdError::unavailable("accessibility is restarting".into()))?
        .map(drop)
}
