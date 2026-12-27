use std::path::Path;

use serde_json::{Value, json};

use super::TOPIC;
use super::catalog::{self, NamedLayout, RULES_LIST};
use super::copilot_key::CopilotWatch;
use super::devices::Attached;
use super::hyprland::{InEffect, Speeds, copilot_key_in_effect};
use super::keyboard::{AccentKey, Keyboard, SwitchKey};
use super::letters::right_alt_is_taken_by;
use super::swapped::{Swapped, offered};
use crate::module::Ctx;
use crate::modules::theme::settings_file::InputSetting;

pub(super) async fn publish(
    ctx: &Ctx,
    attached: Option<&Attached>,
    stored: &InputSetting,
    copilot_watch: Option<CopilotWatch>,
) {
    let (in_effect, speeds, copilot_key) =
        tokio::join!(InEffect::read(), Speeds::read(), copilot_key_in_effect());
    let read = in_effect.and_then(|in_effect| Ok((in_effect, speeds?)));
    let (in_effect, speeds) = match read {
        Ok(read) => read,
        Err(error) => {
            log::warn!("input: asking Hyprland: {error}");
            if ctx.hub.published(TOPIC).is_some() {
                return;
            }
            Default::default()
        }
    };
    let keyboard = in_effect.keyboard.clone().unwrap_or_default();
    let mut state = json!({
        "layouts": named_layouts(&keyboard).await,
        "options": keyboard.options,
        "switch_with": keyboard.switch_with().map(SwitchKey::key),
        "caps": keyboard.caps().key(),
        "accent_key": keyboard.accent().map(AccentKey::key),
        "accent_keys": accent_keys_offered(&keyboard).await,
        "copilot_watch": copilot_watch.filter(|_| copilot_key.is_null()),
        "copilot_key": copilot_key,
    });
    add(&mut state, feel(&in_effect, speeds));
    add(&mut state, hardware(&in_effect, attached, stored));
    ctx.state(TOPIC, state);
}

fn add(state: &mut Value, more: Value) {
    if let (Value::Object(state), Value::Object(more)) = (state, more) {
        state.extend(more);
    }
}

fn feel(in_effect: &InEffect, speeds: Speeds) -> Value {
    json!({
        "repeat_rate": in_effect.repeat_rate,
        "repeat_delay": in_effect.repeat_delay,
        "sensitivity": in_effect.sensitivity,
        "sensitivity_default": speeds.sensitivity_default,
        "touchpad_sensitivity": speeds.touchpad_sensitivity,
        "mouse_acceleration": in_effect.mouse_acceleration,
        "natural_scroll_mouse": in_effect.natural_scroll_mouse,
        "natural_scroll_touchpad": in_effect.natural_scroll_touchpad,
        "mouse_scroll_speed": in_effect.mouse_scroll_speed,
        "mouse_scroll_speed_default": speeds.mouse_scroll_speed_default,
        "scroll_speed": in_effect.scroll_speed,
        "scroll_speed_default": speeds.scroll_speed_default,
        "tap_to_click": in_effect.tap_to_click,
        "right_click_corner": in_effect.right_click_corner,
        "left_handed": in_effect.left_handed,
        "middle_click_paste": in_effect.middle_click_paste,
    })
}

fn hardware(in_effect: &InEffect, attached: Option<&Attached>, stored: &InputSetting) -> Value {
    let swapped = Swapped::stored(stored.swap_alt_super.as_deref());
    let keyboards: Vec<Value> = attached
        .iter()
        .flat_map(|attached| &attached.keyboards)
        .filter(|keyboard| offered(keyboard))
        .map(|keyboard| {
            json!({
                "key": keyboard.key(),
                "name": keyboard.name,
                "built_in": !keyboard.external,
                "swapped": swapped.has(keyboard),
            })
        })
        .collect();
    let number_pad =
        stored.number_pad || stored.num_lock || attached.is_some_and(Attached::number_pad_claimed);
    json!({
        "has_touchpad": attached.map(|attached| !attached.touchpads.is_empty()),
        "clickpad": attached.map(|attached| attached.clickpad),
        "has_mouse": attached.map(|attached| attached.mouse),
        "number_pad": number_pad,
        "num_lock": in_effect.num_lock,
        "keyboards": keyboards,
    })
}

async fn accent_keys_offered(keyboard: &Keyboard) -> Vec<&'static str> {
    let right_alt_taken = right_alt_is_taken_by(keyboard).await;
    let now = keyboard.accent();
    AccentKey::ALL
        .into_iter()
        .filter(|key| *key != AccentKey::RightAlt || !right_alt_taken || now == Some(*key))
        .map(AccentKey::key)
        .collect()
}

async fn named_layouts(keyboard: &Keyboard) -> Vec<NamedLayout> {
    let layouts = keyboard.layouts.clone();
    let named = tokio::task::spawn_blocking(move || {
        let named = catalog::names(Path::new(RULES_LIST), &layouts);
        (named, layouts)
    })
    .await;
    match named {
        Ok((Ok(named), _)) => named,
        Ok((Err(error), layouts)) => {
            log::warn!("input: naming the layouts from {RULES_LIST}: {error}");
            catalog::unnamed(&layouts)
        }
        Err(error) => {
            log::warn!("input: naming the layouts: {error}");
            catalog::unnamed(&keyboard.layouts)
        }
    }
}
