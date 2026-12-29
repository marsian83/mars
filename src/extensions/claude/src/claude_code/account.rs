use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;
use tokio::process::Command;
use tokio::time;

const ANSWERS_WITHIN: Duration = Duration::from_secs(20);
const CLAUDE_AI: &str = "claude.ai";

#[derive(Default)]
pub(super) struct Permissions {
    pub(super) allows_remote_control: bool,
    trusted: Vec<PathBuf>,
}

impl Permissions {
    #[must_use]
    pub(super) fn read(claude_json: &Path) -> Option<Permissions> {
        let text = fs::read(claude_json).ok()?;
        let file = serde_json::from_slice::<Value>(&text).ok()?;
        Some(Permissions::of(&file))
    }

    fn of(file: &Value) -> Permissions {
        let trusted = file["projects"].as_object().map_or_else(Vec::new, |all| {
            all.iter()
                .filter(|(_, project)| project["hasTrustDialogAccepted"] == true)
                .map(|(folder, _)| PathBuf::from(folder))
                .collect()
        });
        Permissions {
            allows_remote_control: file["remoteDialogSeen"] == true,
            trusted,
        }
    }

    #[must_use]
    pub(super) fn trusts(&self, folder: &Path) -> bool {
        folder
            .ancestors()
            .any(|above| self.trusted.iter().any(|trusted| trusted == above))
    }
}

pub(super) async fn signed_in(claude: &Path) -> Option<bool> {
    let asked = Command::new(claude)
        .args(["auth", "status", "--json"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = time::timeout(ANSWERS_WITHIN, asked).await.ok()?.ok()?;
    let status = serde_json::from_slice::<Value>(&output.stdout).ok()?;
    let logged_in = status["loggedIn"].as_bool()?;
    Some(logged_in && status["authMethod"] == CLAUDE_AI)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_folder_inside_a_trusted_one_is_trusted() {
        let permissions = Permissions::of(&json!({"projects": {
            "/home/alice/dev": {"hasTrustDialogAccepted": true},
            "/home/alice/other": {"hasTrustDialogAccepted": false},
        }}));
        assert!(permissions.trusts(Path::new("/home/alice/dev/site")));
        assert!(permissions.trusts(Path::new("/home/alice/dev")));
        assert!(!permissions.trusts(Path::new("/home/alice/other")));
        assert!(!permissions.trusts(Path::new("/home/alice/devices")));
        assert!(!permissions.allows_remote_control);
    }
}
