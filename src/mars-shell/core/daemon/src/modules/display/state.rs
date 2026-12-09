use std::path::Path;

use serde_json::Value;
use serde_json::json;

use super::lights::keyboard_light;
use super::lights::panel_backlight;
use super::night_light::NightShown;
use crate::util::py;
use crate::util::sysfs;

#[must_use]
pub(crate) fn percent(level: i64, top: i64) -> Option<i64> {
    (top != 0).then(|| py::round(100.0 * level as f64 / top as f64))
}

fn backlight_state(dev: &Path) -> Option<Value> {
    let value = sysfs::int(&dev.join("brightness"))?;
    let top = sysfs::int(&dev.join("max_brightness"))?;
    let name = dev.file_name()?.to_string_lossy().into_owned();
    let level = if top > 0 {
        value as f64 / top as f64
    } else {
        0.0
    };
    Some(json!({
        "device": name, "value": value, "max": top, "level": level, "percent": percent(value, top),
    }))
}

fn keyboard_state(led: &Path) -> Option<Value> {
    let level = sysfs::int(&led.join("brightness"))?;
    let top = sysfs::int(&led.join("max_brightness"))?;
    Some(json!({"level": level, "max": top}))
}

pub(super) fn read(root: &Path, runtime: &Path, night: &NightShown) -> Value {
    json!({
        "backlight": panel_backlight(root).and_then(|dev| backlight_state(&dev)),
        "kbd": keyboard_light(root).and_then(|led| keyboard_state(&led)),
        "nightlight": night.published(runtime),
    })
}

pub(super) async fn read_off_the_loop(
    root: &Path,
    runtime: &Path,
    night: NightShown,
) -> anyhow::Result<Value> {
    let (root, runtime) = (root.to_path_buf(), runtime.to_path_buf());
    Ok(tokio::task::spawn_blocking(move || read(&root, &runtime, &night)).await?)
}
