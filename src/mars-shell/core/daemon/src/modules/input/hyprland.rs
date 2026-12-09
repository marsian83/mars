use serde_json::{Value, json};

use super::asked::in_hundredths;
use super::copilot_key::CopilotKeyUse;
use super::keyboard::Keyboard;
use crate::mailbox::CmdError;
use crate::modules::hypr::socket;

const KEYMAP_FILE: &str = "input.lua";
const FEEL_FILE: &str = "input-feel.lua";
const COPILOT_KEY_FILE: &str = "copilot-key.lua";
const SENSITIVITY_DEFAULT: &str = "return mars_input_defaults.sensitivity";
const SCROLL_SPEED_DEFAULT: &str = "return mars_input_defaults.scroll_speed";
const COPILOT_KEY_IN_USE: &str = "local key = mars_copilot_key \
    if not key or not key.recorded then return 'none' end \
    local plugin = hl.plugin and hl.plugin.mars_copilot \
    local said, status = pcall(function() return plugin.status() end) \
    local rewrites = said and type(status) == 'table' and status.rewriting == true \
    return table.concat({ key.choice, key.wanted, key.default, tostring(key.holds), \
    tostring(key.installed), tostring(rewrites) }, ' ')";
const DEVICES_QUERY: &str = "devices";
const TOUCHPAD_WORD: &str = "touchpad";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Keymap,
    Feel,
    CopilotKey,
}

impl Part {
    fn file(self) -> &'static str {
        match self {
            Part::Keymap => KEYMAP_FILE,
            Part::Feel => FEEL_FILE,
            Part::CopilotKey => COPILOT_KEY_FILE,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct HyprOption {
    name: &'static str,
    kind: &'static str,
}

const KB_LAYOUT_OPTION: HyprOption = HyprOption {
    name: "input:kb_layout",
    kind: "str",
};
const KB_VARIANT_OPTION: HyprOption = HyprOption {
    name: "input:kb_variant",
    kind: "str",
};
const KB_OPTIONS_OPTION: HyprOption = HyprOption {
    name: "input:kb_options",
    kind: "str",
};
pub(super) const REPEAT_RATE_OPTION: HyprOption = HyprOption {
    name: "input:repeat_rate",
    kind: "int",
};
pub(super) const REPEAT_DELAY_OPTION: HyprOption = HyprOption {
    name: "input:repeat_delay",
    kind: "int",
};
pub(super) const SENSITIVITY_OPTION: HyprOption = HyprOption {
    name: "input:sensitivity",
    kind: "float",
};
pub(super) const NATURAL_SCROLL_OPTION: HyprOption = HyprOption {
    name: "input:natural_scroll",
    kind: "bool",
};
pub(super) const TOUCHPAD_NATURAL_SCROLL_OPTION: HyprOption = HyprOption {
    name: "input:touchpad:natural_scroll",
    kind: "bool",
};
pub(super) const TAP_TO_CLICK_OPTION: HyprOption = HyprOption {
    name: "input:touchpad:tap-to-click",
    kind: "bool",
};
pub(super) const SCROLL_FACTOR_OPTION: HyprOption = HyprOption {
    name: "input:touchpad:scroll_factor",
    kind: "float",
};

impl HyprOption {
    pub(super) async fn value(self) -> Value {
        socket::query(&format!("getoption {}", self.name))
            .await
            .ok()
            .and_then(|answer| answer.get(self.kind).cloned())
            .unwrap_or(Value::Null)
    }

    pub(super) async fn hundredths(self) -> Value {
        self.value()
            .await
            .as_f64()
            .map_or(Value::Null, |number| json!(in_hundredths(number)))
    }
}

async fn feel_default(code: &str) -> Value {
    socket::lua_returned(code)
        .await
        .ok()
        .and_then(|answer| answer.parse::<f64>().ok())
        .map_or(Value::Null, |number| json!(in_hundredths(number)))
}

pub(super) async fn sensitivity_default() -> Value {
    feel_default(SENSITIVITY_DEFAULT).await
}

pub(super) async fn scroll_speed_default() -> Value {
    feel_default(SCROLL_SPEED_DEFAULT).await
}

pub(super) async fn copilot_key_in_effect() -> Value {
    let Ok(said) = socket::lua_returned(COPILOT_KEY_IN_USE).await else {
        return Value::Null;
    };
    CopilotKeyUse::of(&said).map_or(Value::Null, |in_use| json!(in_use))
}

pub(super) async fn keyboard_in_effect() -> Option<Keyboard> {
    let (layout, variant, options) = tokio::join!(
        KB_LAYOUT_OPTION.value(),
        KB_VARIANT_OPTION.value(),
        KB_OPTIONS_OPTION.value()
    );
    Some(Keyboard::of(
        layout.as_str()?,
        variant.as_str()?,
        options.as_str()?,
    ))
}

pub(super) async fn has_touchpad() -> bool {
    let Ok(devices) = socket::query(DEVICES_QUERY).await else {
        return false;
    };
    devices["mice"].as_array().is_some_and(|mice| {
        mice.iter().any(|mouse| {
            mouse["name"]
                .as_str()
                .is_some_and(|name| name.contains(TOUCHPAD_WORD))
        })
    })
}

pub(super) async fn run_again(parts: &[Part]) -> Result<(), CmdError> {
    let mut first_failure = None;
    for part in parts {
        if let Err(error) = socket::config_file_runs_again(part.file()).await {
            first_failure.get_or_insert_with(|| {
                CmdError::new("failed", format!("{}: {error}", part.file()))
            });
        }
    }
    first_failure.map_or(Ok(()), Err)
}
