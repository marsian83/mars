use std::collections::HashMap;
use std::io;

use serde_json::{Value, json};

use super::asked::in_hundredths;
use super::copilot_key::CopilotKeyUse;
use super::keyboard::Keyboard;
use crate::mailbox::CmdError;
use crate::modules::hypr::socket::{self, LuaVerb};

const KEYMAP_FILE: &str = "input.lua";
const FEEL_FILE: &str = "input-feel.lua";
const TOUCHPADS_FILE: &str = "touchpad-feel.lua";
const COPILOT_KEY_FILE: &str = "copilot-key.lua";
const KEY_WATCH_FILE: &str = "key-watch.lua";
const STOP_WATCHING_KEYS: &str = "if mars_stop_watching_keys then mars_stop_watching_keys() end";
const SETTINGS_ASKS: &str = "if mars_settings_asks_for_copilot_key then \
    mars_settings_asks_for_copilot_key(true) end";
const SETTINGS_ASKS_NO_MORE: &str = "if mars_settings_asks_for_copilot_key then \
    mars_settings_asks_for_copilot_key(false) end";
const SPEEDS: &str = "local from = mars_input_defaults \
    return table.concat({ tostring(from.sensitivity), tostring(from.scroll_speed), \
    tostring(from.mouse_scroll_speed), tostring(mars_touchpad_sensitivity) }, ' ')";
const STRAIGHT: &str = "flat";
const COPILOT_KEY_IN_USE: &str = "local key = mars_copilot_key \
    if not key or not key.recorded then return 'none' end \
    local plugin = hl.plugin and hl.plugin.mars_copilot \
    local said, status = pcall(function() return plugin.status() end) \
    local rewrites = said and type(status) == 'table' and status.rewriting == true \
    return table.concat({ key.choice, key.wanted, key.default, tostring(key.holds), \
    tostring(key.installed), tostring(rewrites) }, ' ')";
const DEVICES_QUERY: &str = "devices";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Keymap,
    Feel,
    Touchpads,
    CopilotKey,
}

impl Part {
    fn file(self) -> &'static str {
        match self {
            Part::Keymap => KEYMAP_FILE,
            Part::Feel => FEEL_FILE,
            Part::Touchpads => TOUCHPADS_FILE,
            Part::CopilotKey => COPILOT_KEY_FILE,
        }
    }
}

#[derive(Clone, Copy)]
struct HyprOption {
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
const REPEAT_RATE_OPTION: HyprOption = HyprOption {
    name: "input:repeat_rate",
    kind: "int",
};
const REPEAT_DELAY_OPTION: HyprOption = HyprOption {
    name: "input:repeat_delay",
    kind: "int",
};
const SENSITIVITY_OPTION: HyprOption = HyprOption {
    name: "input:sensitivity",
    kind: "float",
};
const NATURAL_SCROLL_OPTION: HyprOption = HyprOption {
    name: "input:natural_scroll",
    kind: "bool",
};
const TOUCHPAD_NATURAL_SCROLL_OPTION: HyprOption = HyprOption {
    name: "input:touchpad:natural_scroll",
    kind: "bool",
};
const TAP_TO_CLICK_OPTION: HyprOption = HyprOption {
    name: "input:touchpad:tap-to-click",
    kind: "bool",
};
const SCROLL_FACTOR_OPTION: HyprOption = HyprOption {
    name: "input:touchpad:scroll_factor",
    kind: "float",
};

const ACCELERATION_OPTION: HyprOption = HyprOption {
    name: "input:accel_profile",
    kind: "str",
};
const LEFT_HANDED_OPTION: HyprOption = HyprOption {
    name: "input:left_handed",
    kind: "bool",
};
const MOUSE_SCROLL_FACTOR_OPTION: HyprOption = HyprOption {
    name: "input:scroll_factor",
    kind: "float",
};
const MIDDLE_CLICK_PASTE_OPTION: HyprOption = HyprOption {
    name: "misc:middle_click_paste",
    kind: "bool",
};
const CLICK_BY_FINGERS_OPTION: HyprOption = HyprOption {
    name: "input:touchpad:clickfinger_behavior",
    kind: "bool",
};
const NUM_LOCK_OPTION: HyprOption = HyprOption {
    name: "input:numlock_by_default",
    kind: "bool",
};

impl HyprOption {
    fn ask(self) -> String {
        format!("getoption {}", self.name)
    }

    fn value(self, answer: Option<&Value>) -> Value {
        answer
            .and_then(|answer| answer.get(self.kind).cloned())
            .unwrap_or(Value::Null)
    }

    fn hundredths(self, answer: Option<&Value>) -> Value {
        self.value(answer)
            .as_f64()
            .map_or(Value::Null, |number| json!(in_hundredths(number)))
    }
}

#[derive(Default)]
pub(super) struct InEffect {
    pub(super) keyboard: Option<Keyboard>,
    pub(super) repeat_rate: Value,
    pub(super) repeat_delay: Value,
    pub(super) sensitivity: Value,
    pub(super) natural_scroll_mouse: Value,
    pub(super) natural_scroll_touchpad: Value,
    pub(super) tap_to_click: Value,
    pub(super) scroll_speed: Value,
    pub(super) mouse_acceleration: Value,
    pub(super) left_handed: Value,
    pub(super) mouse_scroll_speed: Value,
    pub(super) middle_click_paste: Value,
    pub(super) right_click_corner: Value,
    pub(super) num_lock: Value,
}

const ASKED: [HyprOption; 16] = [
    KB_LAYOUT_OPTION,
    KB_VARIANT_OPTION,
    KB_OPTIONS_OPTION,
    REPEAT_RATE_OPTION,
    REPEAT_DELAY_OPTION,
    SENSITIVITY_OPTION,
    NATURAL_SCROLL_OPTION,
    TOUCHPAD_NATURAL_SCROLL_OPTION,
    TAP_TO_CLICK_OPTION,
    SCROLL_FACTOR_OPTION,
    ACCELERATION_OPTION,
    LEFT_HANDED_OPTION,
    MOUSE_SCROLL_FACTOR_OPTION,
    MIDDLE_CLICK_PASTE_OPTION,
    CLICK_BY_FINGERS_OPTION,
    NUM_LOCK_OPTION,
];

impl InEffect {
    pub(super) async fn read() -> io::Result<Self> {
        let answers = answers(ASKED.map(HyprOption::ask)).await?;
        let answered: HashMap<&str, &Value> = ASKED
            .iter()
            .zip(&answers)
            .filter_map(|(option, answer)| Some((option.name, answer.as_ref()?)))
            .collect();
        let answer = |option: HyprOption| answered.get(option.name).copied();
        let value = |option: HyprOption| option.value(answer(option));
        let hundredths = |option: HyprOption| option.hundredths(answer(option));
        Ok(Self {
            keyboard: keyboard_of(
                answer(KB_LAYOUT_OPTION),
                answer(KB_VARIANT_OPTION),
                answer(KB_OPTIONS_OPTION),
            ),
            repeat_rate: value(REPEAT_RATE_OPTION),
            repeat_delay: value(REPEAT_DELAY_OPTION),
            sensitivity: hundredths(SENSITIVITY_OPTION),
            natural_scroll_mouse: value(NATURAL_SCROLL_OPTION),
            natural_scroll_touchpad: value(TOUCHPAD_NATURAL_SCROLL_OPTION),
            tap_to_click: value(TAP_TO_CLICK_OPTION),
            scroll_speed: hundredths(SCROLL_FACTOR_OPTION),
            mouse_acceleration: value(ACCELERATION_OPTION)
                .as_str()
                .map_or(Value::Null, |profile| json!(profile != STRAIGHT)),
            left_handed: value(LEFT_HANDED_OPTION),
            mouse_scroll_speed: hundredths(MOUSE_SCROLL_FACTOR_OPTION),
            middle_click_paste: value(MIDDLE_CLICK_PASTE_OPTION),
            right_click_corner: value(CLICK_BY_FINGERS_OPTION)
                .as_bool()
                .map_or(Value::Null, |by_fingers| json!(!by_fingers)),
            num_lock: value(NUM_LOCK_OPTION),
        })
    }
}

async fn answers<const COUNT: usize>(asks: [String; COUNT]) -> io::Result<[Option<Value>; COUNT]> {
    socket::query_each(&asks)
        .await?
        .try_into()
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Speeds {
    pub(super) sensitivity_default: Option<f64>,
    pub(super) scroll_speed_default: Option<f64>,
    pub(super) mouse_scroll_speed_default: Option<f64>,
    pub(super) touchpad_sensitivity: Option<f64>,
}

impl Speeds {
    pub(super) async fn read() -> io::Result<Speeds> {
        let said = socket::lua_returned(SPEEDS).await?;
        Ok(Speeds::of(&said))
    }

    fn of(said: &str) -> Speeds {
        let mut numbers = said
            .split(' ')
            .map(|number| number.parse().ok().map(in_hundredths));
        let mut next = || numbers.next().flatten();
        Speeds {
            sensitivity_default: next(),
            scroll_speed_default: next(),
            mouse_scroll_speed_default: next(),
            touchpad_sensitivity: next(),
        }
    }
}

pub(super) async fn sensitivity_in_effect() -> Option<f64> {
    let [sensitivity] = answers([SENSITIVITY_OPTION.ask()]).await.ok()?;
    SENSITIVITY_OPTION.hundredths(sensitivity.as_ref()).as_f64()
}

pub(super) async fn devices() -> io::Result<Value> {
    socket::query(DEVICES_QUERY).await
}

pub(super) async fn watch_keys() -> io::Result<()> {
    socket::config_file_runs_again(KEY_WATCH_FILE).await
}

pub(super) async fn stop_watching_keys() -> io::Result<()> {
    socket::lua(LuaVerb::Eval, STOP_WATCHING_KEYS)
        .await
        .map(drop)
}

pub(super) async fn settings_asks_for_copilot_key(asks: bool) -> io::Result<()> {
    let said = if asks {
        SETTINGS_ASKS
    } else {
        SETTINGS_ASKS_NO_MORE
    };
    socket::lua(LuaVerb::Eval, said).await.map(drop)
}

pub(super) async fn copilot_key_in_effect() -> Value {
    let Ok(said) = socket::lua_returned(COPILOT_KEY_IN_USE).await else {
        return Value::Null;
    };
    CopilotKeyUse::of(&said).map_or(Value::Null, |in_use| json!(in_use))
}

pub(super) async fn keyboard_in_effect() -> Option<Keyboard> {
    let [layout, variant, options] = answers([
        KB_LAYOUT_OPTION.ask(),
        KB_VARIANT_OPTION.ask(),
        KB_OPTIONS_OPTION.ask(),
    ])
    .await
    .ok()?;
    keyboard_of(layout.as_ref(), variant.as_ref(), options.as_ref())
}

fn keyboard_of(
    layout: Option<&Value>,
    variant: Option<&Value>,
    options: Option<&Value>,
) -> Option<Keyboard> {
    Some(Keyboard::of(
        KB_LAYOUT_OPTION.value(layout).as_str()?,
        KB_VARIANT_OPTION.value(variant).as_str()?,
        KB_OPTIONS_OPTION.value(options).as_str()?,
    ))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speeds_a_file_from_before_this_version_doesnt_know_are_unknown() {
        assert_eq!(
            Speeds::of("0 0.4 1 0.3"),
            Speeds {
                sensitivity_default: Some(0.0),
                scroll_speed_default: Some(0.4),
                mouse_scroll_speed_default: Some(1.0),
                touchpad_sensitivity: Some(0.3),
            }
        );
        assert_eq!(
            Speeds::of("0 0.4 nil nil"),
            Speeds {
                sensitivity_default: Some(0.0),
                scroll_speed_default: Some(0.4),
                ..Speeds::default()
            }
        );
    }
}
