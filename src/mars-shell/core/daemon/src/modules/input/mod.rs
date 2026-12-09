mod asked;
mod catalog;
mod copilot_key;
mod hyprland;
mod keyboard;

use std::path::Path;

use mars_core_proto::Kind;
use serde_json::{Value, json};

use crate::mailbox::CmdError;
use crate::module::{BoxFuture, Ctx, Module};
use crate::modules::gesture;
use crate::modules::theme::settings_file::Entry;
use crate::modules::theme::trial::{Mode, SettingsFiles};
use asked::{Asked, COPILOT_KEY, KB_LAYOUT, KB_OPTIONS, KB_VARIANT};
use catalog::{NamedLayout, RULES_LIST};
use copilot_key::CopilotChoice;
use hyprland::{
    NATURAL_SCROLL_OPTION, REPEAT_DELAY_OPTION, REPEAT_RATE_OPTION, SCROLL_FACTOR_OPTION,
    SENSITIVITY_OPTION, TAP_TO_CLICK_OPTION, TOUCHPAD_NATURAL_SCROLL_OPTION, copilot_key_in_effect,
    has_touchpad, keyboard_in_effect, run_again, scroll_speed_default, sensitivity_default,
};
use keyboard::{Keyboard, KeyboardAsk, SwitchKey};

pub(super) use copilot_key::CopilotKey;
pub(super) use keyboard::layout_switch_combos;

const TOPIC: &str = "input";
const TABLE: &str = "input";
pub(super) const MODULE: &str = "input";
pub(super) const HYPRLAND_RELOADED: &str = "input.hyprland_reloaded";

pub(super) struct Input;

impl Module for Input {
    fn id(&self) -> &'static str {
        MODULE
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(TOPIC.into(), Kind::State)]
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let files = SettingsFiles::of(&ctx.opts.dir);
            let mut followed = ctx
                .hub
                .subscribed(TOPIC)
                .expect("the module declares its topic before it runs");
            if *followed.borrow_and_update() {
                publish(&ctx).await;
            }
            loop {
                let cmd = tokio::select! {
                    changed = followed.changed() => {
                        changed?;
                        if *followed.borrow_and_update() {
                            publish(&ctx).await;
                        }
                        continue;
                    }
                    cmd = ctx.cmd() => cmd,
                };
                let looked_at = *followed.borrow();
                match cmd.verb.as_str() {
                    "input.set" => {
                        let done = applied(&ctx, &files, &cmd.args).await;
                        if looked_at {
                            publish(&ctx).await;
                        }
                        cmd.reply.send(done.map(|()| json!({})));
                    }
                    "input.layouts" => cmd.reply.send(
                        read_catalog()
                            .await
                            .map(|layouts| json!({ "layouts": layouts })),
                    ),
                    HYPRLAND_RELOADED if cmd.from.role.is_none() => {
                        if looked_at {
                            publish(&ctx).await;
                        }
                        cmd.reply.send(Ok(json!({})));
                    }
                    verb => cmd
                        .reply
                        .err(CmdError::unknown(format!("no command {verb}"))),
                }
            }
        })
    }
}

async fn publish(ctx: &Ctx) {
    let (
        keyboard,
        repeat_rate,
        repeat_delay,
        sensitivity,
        natural_scroll_mouse,
        natural_scroll_touchpad,
        tap_to_click,
        scroll_speed,
        sensitivity_from,
        scroll_speed_from,
        touchpad_found,
        copilot_key,
    ) = tokio::join!(
        keyboard_in_effect(),
        REPEAT_RATE_OPTION.value(),
        REPEAT_DELAY_OPTION.value(),
        SENSITIVITY_OPTION.hundredths(),
        NATURAL_SCROLL_OPTION.value(),
        TOUCHPAD_NATURAL_SCROLL_OPTION.value(),
        TAP_TO_CLICK_OPTION.value(),
        SCROLL_FACTOR_OPTION.hundredths(),
        sensitivity_default(),
        scroll_speed_default(),
        has_touchpad(),
        copilot_key_in_effect()
    );
    let keyboard = keyboard.unwrap_or_default();
    let layouts = named_layouts(&keyboard).await;
    let switch_with = keyboard.switch_with().map(SwitchKey::key);
    let caps = keyboard.caps().key();
    ctx.state(
        TOPIC,
        json!({
            "layouts": layouts,
            "options": keyboard.options,
            "switch_with": switch_with,
            "caps": caps,
            "repeat_rate": repeat_rate,
            "repeat_delay": repeat_delay,
            "sensitivity": sensitivity,
            "sensitivity_default": sensitivity_from,
            "natural_scroll_mouse": natural_scroll_mouse,
            "natural_scroll_touchpad": natural_scroll_touchpad,
            "tap_to_click": tap_to_click,
            "scroll_speed": scroll_speed,
            "scroll_speed_default": scroll_speed_from,
            "has_touchpad": touchpad_found,
            "copilot_key": copilot_key,
        }),
    );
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

async fn applied(ctx: &Ctx, files: &SettingsFiles, args: &Value) -> Result<(), CmdError> {
    ctx.acting()?;
    let asked = Asked::from_args(args)?;
    let parts = asked.parts();
    let Asked {
        keyboard,
        mut entries,
        sensitivity,
        copilot_key,
    } = asked;
    if !keyboard.is_empty() {
        entries.extend(keyboard_entries(&keyboard).await?);
    }
    if let Some(choice) = copilot_key {
        entries.push(copilot_key_entry(choice).await?);
    }
    let files = files.clone();
    tokio::task::spawn_blocking(move || files.written(Mode::Save, TABLE, &entries))
        .await
        .map_err(|error| CmdError::new("internal", error.to_string()))?
        .map_err(|error| CmdError::new("failed", error.to_string()))?;
    let ran = run_again(&parts).await;
    if let (Ok(()), Some(speed)) = (&ran, sensitivity) {
        ctx.hub.tell(
            gesture::MODULE,
            gesture::POINTER_SPEED,
            json!({ "speed": speed }),
        );
    }
    ran
}

async fn copilot_key_entry(choice: CopilotChoice) -> Result<(&'static str, Entry), CmdError> {
    let recorded = CopilotKey::recorded().await;
    Ok((COPILOT_KEY, choice.written_for(recorded.as_ref())?))
}

async fn keyboard_entries(ask: &KeyboardAsk) -> Result<Vec<(&'static str, Entry)>, CmdError> {
    let now = keyboard_in_effect().await.ok_or_else(|| {
        CmdError::new(
            "failed",
            "asking Hyprland for the keyboard's layouts".to_string(),
        )
    })?;
    if let Some(layouts) = &ask.layouts {
        let wanted = layouts.clone();
        let unlisted = tokio::task::spawn_blocking(move || {
            catalog::first_unlisted(Path::new(RULES_LIST), &wanted)
        })
        .await
        .map_err(|error| CmdError::new("internal", error.to_string()))?
        .map_err(|error| CmdError::new("failed", format!("{RULES_LIST}: {error}")))?;
        if let Some(unknown) = unlisted {
            return Err(CmdError::bad_request(format!(
                "layouts: {RULES_LIST} lists no layout {} with variant \"{}\"",
                unknown.layout, unknown.variant
            )));
        }
    }
    let after = now.after(ask);
    let mut entries = vec![(KB_OPTIONS, Entry::Text(after.kb_options()))];
    if ask.layouts.is_some() {
        entries.push((KB_LAYOUT, Entry::Text(after.kb_layout())));
        entries.push((KB_VARIANT, Entry::Text(after.kb_variant())));
    }
    Ok(entries)
}

async fn read_catalog() -> Result<Vec<NamedLayout>, CmdError> {
    tokio::task::spawn_blocking(|| catalog::catalog(Path::new(RULES_LIST)))
        .await
        .map_err(|error| CmdError::new("internal", error.to_string()))?
        .map_err(|error| CmdError::new("failed", format!("{RULES_LIST}: {error}")))
}
