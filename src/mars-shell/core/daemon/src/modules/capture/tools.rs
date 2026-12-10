use std::process::{Command, Stdio};

use serde_json::Value;

use crate::mailbox::CmdError;
use crate::util::app_scope::{self, APP_SLICE, AppScope};
use crate::util::child_env::child_env;
use crate::util::user_manager::UserManager;

const SCREENSHOT: &str = "mars-screenshot";
const RECORD: &str = "mars-toggle-screen-record";
const COLOR_PICKER: &str = "hyprpicker";
const PICK_AND_COPY: &str = "-a";
const TO_CLIPBOARD: &str = "--clipboard";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Area {
    Region,
    Window,
    Screen,
}

impl Area {
    fn named(name: &str) -> Option<Area> {
        match name {
            "region" => Some(Area::Region),
            "window" => Some(Area::Window),
            "screen" => Some(Area::Screen),
            _ => None,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Area::Region => "region",
            Area::Window => "window",
            Area::Screen => "screen",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kept {
    InPictures,
    OnlyInClipboard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tool {
    Screenshot(Area, Kept),
    Record(Kept),
    PickColor,
}

impl Tool {
    pub(super) fn asked(verb: &str, args: &Value) -> Result<Tool, CmdError> {
        let kept = if args.get("clipboard").and_then(Value::as_bool) == Some(true) {
            Kept::OnlyInClipboard
        } else {
            Kept::InPictures
        };
        match verb {
            "capture.screenshot" => {
                let area = match args.get("area").and_then(Value::as_str) {
                    None => Area::Region,
                    Some(name) => Area::named(name).ok_or_else(|| {
                        CmdError::bad_request(format!("no area {name}: region, window or screen"))
                    })?,
                };
                Ok(Tool::Screenshot(area, kept))
            }
            "capture.record" => Ok(Tool::Record(kept)),
            "capture.pick_color" => Ok(Tool::PickColor),
            other => Err(CmdError::unknown(format!("no command {other}"))),
        }
    }

    #[must_use]
    pub(super) fn said(words: &[&str]) -> Option<Tool> {
        let (words, kept) = match words {
            [rest @ .., TO_CLIPBOARD] => (rest, Kept::OnlyInClipboard),
            all => (all, Kept::InPictures),
        };
        match (words, kept) {
            (["screenshot"], _) => Some(Tool::Screenshot(Area::Region, kept)),
            (["screenshot", area], _) => Area::named(area).map(|area| Tool::Screenshot(area, kept)),
            (["record"], _) => Some(Tool::Record(kept)),
            (["pick-color"], Kept::InPictures) => Some(Tool::PickColor),
            _ => None,
        }
    }

    fn argv(self) -> Vec<&'static str> {
        let (mut argv, kept) = match self {
            Tool::Screenshot(area, kept) => (vec![SCREENSHOT, area.word()], kept),
            Tool::Record(kept) => (vec![RECORD], kept),
            Tool::PickColor => (vec![COLOR_PICKER, PICK_AND_COPY], Kept::InPictures),
        };
        if kept == Kept::OnlyInClipboard {
            argv.push(TO_CLIPBOARD);
        }
        argv
    }

    fn description(self) -> &'static str {
        match self {
            Tool::Screenshot(..) => "Screenshot",
            Tool::Record(_) => "Screen recording",
            Tool::PickColor => "Color picker",
        }
    }
}

pub(super) async fn start(tool: Tool) -> Result<tokio::process::Child, CmdError> {
    let argv = tool.argv();
    let mut command = Command::new(argv[0]);
    command
        .args(&argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    child_env(&mut command, None);
    let scope = AppScope {
        unit: app_scope::fresh_unit_name(argv[0]),
        slice: APP_SLICE.to_string(),
        description: tool.description().to_string(),
        source_path: None,
    };
    let failed = |error: String| CmdError::unavailable(format!("{}: {error}", argv[0]));
    let manager = UserManager::shared()
        .await
        .map_err(|error| failed(error.to_string()))?;
    app_scope::spawn_in_new_scope(command, &scope, manager)
        .await
        .map_err(|error| failed(error.to_string()))
}
