use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::EVAL_TIMEOUT;
use crate::mailbox::CmdError;
use crate::modules::hypr::socket;
use crate::util::xdg;

pub(super) const SHAKE: &str = "shake";
const OFF_FILE: &str = "mars/shake-off";

pub(super) async fn is_off() -> bool {
    tokio::fs::try_exists(off_file()).await.unwrap_or(false)
}

pub(super) fn asked(args: &Value) -> Result<Option<bool>, CmdError> {
    match args.get(SHAKE) {
        None => Ok(None),
        Some(Value::Bool(on)) => Ok(Some(*on)),
        Some(_) => Err(CmdError::bad_request(format!("{SHAKE}: true or false"))),
    }
}

pub(super) async fn set(on: bool, plugin_loaded: bool) -> Result<(), CmdError> {
    let off_file = off_file();
    let kept = if on {
        removed_if_there(&off_file).await
    } else {
        made_if_missing(&off_file).await
    };
    kept.map_err(|error| CmdError::new("failed", format!("{}: {error}", off_file.display())))?;
    if !plugin_loaded {
        return Ok(());
    }
    let code = format!("hl.config({{ plugin = {{ mars_shake = {{ enabled = {on} }} }} }})");
    let answer = socket::eval_within(&code, EVAL_TIMEOUT)
        .await
        .map_err(|error| CmdError::new("failed", error.to_string()))?;
    if answer == "ok" {
        Ok(())
    } else {
        Err(CmdError::new("failed", answer))
    }
}

async fn removed_if_there(file: &Path) -> io::Result<()> {
    match tokio::fs::remove_file(file).await {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        removed => removed,
    }
}

async fn made_if_missing(file: &Path) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        tokio::fs::create_dir_all(folder).await?;
    }
    tokio::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(file)
        .await
        .map(drop)
}

fn off_file() -> PathBuf {
    xdg::user_state().join(OFF_FILE)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn shake_is_a_switch_of_its_own() {
        assert_eq!(asked(&json!({"shake": true})).unwrap(), Some(true));
        assert_eq!(
            asked(&json!({"shake": false, "press": true})).unwrap(),
            Some(false)
        );
        assert_eq!(asked(&json!({"press": true})).unwrap(), None);
        for wrong in [
            json!({"shake": "on"}),
            json!({"shake": 1}),
            json!({"shake": null}),
        ] {
            assert_eq!(asked(&wrong).unwrap_err().code, "bad_request", "{wrong}");
        }
    }
}
