mod backlight;
mod boost;
mod brightness_change;
mod commands;
mod idle;
mod kernel_notified;
mod lights;
mod monitors;
mod night_light;
mod night_setting;
mod night_socket;
mod night_state;
mod state;
mod watches;

pub use backlight::{
    Backlight, BacklightError, Direction, Step, Stepped, brightnessctl, floor_of, keyboard_step,
    read_first, read_keyboard, set_level_command, step_command,
};
pub use lights::{keyboard_light, name_of, panel_backlight};
pub use night_light::NightLightNow;
pub use state::percent;

use std::time::Duration;

use mars_core_proto::Kind;
use serde_json::Value;

use crate::module::BoxFuture;
use crate::module::Ctx;
use crate::module::Module;
use crate::util;
use crate::util::inotify;
use crate::util::inotify::Inotify;
use crate::util::machine_zone::REGION_TOPIC;
use crate::util::xdg;
use commands::BRIGHTNESS;
use commands::Held;
use commands::NIGHT_LIGHT_SET;
use commands::answer_and_show;
use commands::show;
use commands::take_boost_step;
use commands::ui_went_away;
use kernel_notified::changed;
use watches::Watches;
use watches::is_ours;

const LOOK_FOR_BACKLIGHT_EVERY: Duration = Duration::from_secs(30);

pub struct Display;

impl Module for Display {
    fn id(&self) -> &'static str {
        "display"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![("display".into(), Kind::State)]
    }

    fn latest_key(&self, verb: &str, args: &Value) -> Option<String> {
        if verb == BRIGHTNESS
            && let Some(screen) = args.get("screen").and_then(Value::as_str)
        {
            return Some(format!("{verb} {screen}"));
        }
        if verb != NIGHT_LIGHT_SET {
            return Some(verb.to_string());
        }
        let keys: Vec<&str> = args
            .as_object()
            .map(|asked| asked.keys().map(String::as_str).collect())
            .unwrap_or_default();
        Some(format!("{verb} {}", keys.join(",")))
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move { run(ctx).await })
    }
}

async fn run(ctx: Ctx) -> anyhow::Result<()> {
    let root = util::system_root();
    let runtime = xdg::runtime();
    let ino = Inotify::new()?;
    let night_light_wd = ino.add(&runtime, inotify::dir_changes()).ok();
    let mut held = Held::start(&ctx, &runtime).await?;
    let mut ui = ctx.hub.follow(&["ui.shown"]);
    let mut region = ctx.hub.follow(&[REGION_TOPIC]);
    loop {
        let mut watches = Watches::open(&root, &ino);
        show(&ctx, (&root, &runtime), &held).await?;
        loop {
            tokio::select! {
                r = changed(&mut watches.backlight_changed) => if r.is_err() { break },
                r = changed(&mut watches.keyboard_changed) => if r.is_err() {
                    watches.keyboard_changed = None;
                },
                events = ino.events() => if !is_ours(&events?, night_light_wd, &watches) {
                    continue;
                },
                () = tokio::time::sleep(LOOK_FOR_BACKLIGHT_EVERY), if watches.backlight.is_none() => break,
                () = util::sleep_until(held.lightbox.next_step_at()) => {
                    take_boost_step(&mut held.lightbox).await;
                    continue;
                }
                _ = ui.changed_topics() => {
                    ui_went_away(&ctx, &mut held.lightbox).await;
                    continue;
                }
                _ = region.changed_topics() => if !held.night.clock_changed(&ctx.hub) {
                    continue;
                },
                () = held.monitors.heard_news() => {}
                cmd = ctx.cmd() => {
                    answer_and_show(&ctx, cmd, (&root, &runtime), &mut held).await?;
                    continue;
                }
            }
            show(&ctx, (&root, &runtime), &held).await?;
        }
        watches.close(&ino);
    }
}
