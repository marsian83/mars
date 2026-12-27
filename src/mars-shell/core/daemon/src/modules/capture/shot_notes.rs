use std::collections::HashMap;
use std::env;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::tools::Kept;
use crate::module::Ctx;

pub(super) const ANSWERED: &str = "capture.note_answered";
const APP: &str = "Screenshot";
const OPEN_ACTION: &str = "default";

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Shot {
    path: PathBuf,
    kept: Kept,
}

impl Shot {
    #[must_use]
    pub(super) fn said(words: &[&str]) -> Option<Shot> {
        let (kept, path) = match words {
            ["taken", "saved", path] => (Kept::InPictures, path),
            ["taken", "copied", path] => (Kept::OnlyInClipboard, path),
            _ => return None,
        };
        let path = PathBuf::from(path);
        path.is_absolute().then_some(Shot { path, kept })
    }

    fn note(&self) -> Value {
        let (summary, body) = match self.kept {
            Kept::InPictures => ("Screenshot saved", under_home(&self.path)),
            Kept::OnlyInClipboard => ("Screenshot copied", "In the clipboard".into()),
        };
        json!({
            "app": APP,
            "summary": summary,
            "body": body,
            "icon": self.path.to_string_lossy(),
            "suppress_sound": true,
            "flashes": false,
            "actions": [[OPEN_ACTION, "Open"]],
            "answer_to": ANSWERED,
        })
    }
}

fn under_home(path: &Path) -> String {
    env::var_os("HOME")
        .and_then(|home| path.strip_prefix(home).ok())
        .map_or_else(
            || path.display().to_string(),
            |inside| format!("~/{}", inside.display()),
        )
}

#[derive(Default)]
pub(super) struct ShotNotes {
    paths: HashMap<u64, PathBuf>,
}

impl ShotNotes {
    pub(super) async fn post(&mut self, ctx: &Ctx, shot: Shot) {
        if ctx.acting().is_err() {
            return log::info!(
                "capture (observing): would notify of {}",
                shot.path.display()
            );
        }
        match ctx.hub.ask("notify.post", shot.note()).await {
            Ok(Ok(posted)) => {
                if let Some(id) = posted["id"].as_u64() {
                    self.paths.insert(id, shot.path);
                }
            }
            Ok(Err(error)) => log::warn!("capture: telling of a screenshot: {}", error.msg),
            Err(_) => log::warn!("capture: telling of a screenshot: no answer"),
        }
    }

    pub(super) fn answered(&mut self, ctx: &Ctx, args: &Value) {
        if args["key"] != OPEN_ACTION {
            return;
        }
        let Some(path) = args["id"].as_u64().and_then(|id| self.paths.remove(&id)) else {
            return;
        };
        let hub = ctx.hub.clone();
        ctx.spawn(async move {
            if tokio::fs::try_exists(&path).await.unwrap_or(false) {
                hub.tell(
                    "spawn",
                    "spawn.open",
                    json!({"uri": path.to_string_lossy()}),
                );
            } else {
                hub.tell(
                    "notify",
                    "notify.post",
                    json!({"app": APP, "summary": "Screenshot not found",
                           "body": "It was moved or deleted."}),
                );
            }
        });
    }
}
