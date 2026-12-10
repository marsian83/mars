use std::io;
use std::path::PathBuf;
use std::process::Command;
use std::process::Stdio;

use thiserror::Error;

use super::lights::keyboard_light;
use super::lights::name_of;
use super::lights::panel_backlight;
use crate::util::py;
use crate::util::sysfs;
use crate::util::system_root;

const FLOOR_SHARE: f64 = 0.01;
const STEP_PERCENT: i64 = 5;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Direction {
    Up,
    Down,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Step {
    pub direction: Direction,
    pub percent: i64,
}

impl Step {
    #[must_use]
    pub fn parse(arg: &str) -> Option<Step> {
        let direction = match arg {
            "up" => Direction::Up,
            "down" => Direction::Down,
            _ if arg.starts_with('-') => Direction::Down,
            _ => Direction::Up,
        };
        let percent = match arg {
            "up" | "down" => STEP_PERCENT,
            _ => py::int(arg)?.abs(),
        };
        Some(Step { direction, percent })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stepped {
    AtTop,
    AtFloor,
    Brightnessctl(Vec<String>),
}

#[must_use]
pub fn step_command(backlight: &Backlight, step: Step) -> Stepped {
    let floor = floor_of(backlight.max_brightness);
    let change = match step.direction {
        Direction::Up if backlight.brightness >= backlight.max_brightness => return Stepped::AtTop,
        Direction::Down if backlight.brightness <= floor => return Stepped::AtFloor,
        Direction::Up => format!("+{}%", step.percent),
        Direction::Down => format!("{}%-", step.percent),
    };
    Stepped::Brightnessctl(vec![
        "-q".into(),
        "-d".into(),
        backlight.name.clone(),
        format!("--min-value={floor}"),
        "set".into(),
        change,
    ])
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backlight {
    pub name: String,
    pub brightness: i64,
    pub max_brightness: i64,
}

#[derive(Debug, Error)]
pub enum BacklightError {
    #[error("{}: not a number", .0.display())]
    Unreadable(PathBuf),
    #[error("brightnessctl: {0}")]
    Spawn(io::Error),
    #[error("brightnessctl failed ({0})")]
    Failed(std::process::ExitStatus),
    #[error("this machine has no keyboard light")]
    NoKeyboardLight,
}

#[must_use]
pub fn floor_of(top: i64) -> i64 {
    1.max(py::round(top as f64 * FLOOR_SHARE))
}

#[must_use]
pub fn keyboard_step(top: i64) -> i64 {
    1.max(py::round(top as f64 * STEP_PERCENT as f64 / 100.0))
}

pub fn read_first() -> Result<Option<Backlight>, BacklightError> {
    level_of(panel_backlight(&system_root()))
}

pub fn read_keyboard() -> Result<Option<Backlight>, BacklightError> {
    level_of(keyboard_light(&system_root()))
}

fn level_of(light: Option<PathBuf>) -> Result<Option<Backlight>, BacklightError> {
    let Some(dev) = light else {
        return Ok(None);
    };
    let number = |file: &str| {
        let path = dev.join(file);
        sysfs::int(&path).ok_or(BacklightError::Unreadable(path))
    };
    Ok(Some(Backlight {
        name: name_of(&dev),
        brightness: number("brightness")?,
        max_brightness: number("max_brightness")?,
    }))
}

pub fn brightnessctl(args: &[String]) -> Result<(), BacklightError> {
    let status = Command::new("brightnessctl")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(BacklightError::Spawn)?;
    if status.success() {
        Ok(())
    } else {
        Err(BacklightError::Failed(status))
    }
}

pub(super) fn set_value(backlight: &Backlight, value: i64) -> Result<(), BacklightError> {
    set_level(&backlight.name, value)
}

pub(super) fn set_level(device: &str, value: i64) -> Result<(), BacklightError> {
    brightnessctl(&set_level_command(device, value))
}

#[must_use]
pub fn set_level_command(device: &str, value: i64) -> Vec<String> {
    vec![
        "-q".into(),
        "-d".into(),
        device.into(),
        "set".into(),
        value.to_string(),
    ]
}

pub(super) fn step(step: Step) -> Result<(), BacklightError> {
    let Some(backlight) = read_first()? else {
        return Ok(());
    };
    match step_command(&backlight, step) {
        Stepped::Brightnessctl(args) => brightnessctl(&args),
        Stepped::AtTop | Stepped::AtFloor => Ok(()),
    }
}

pub(super) fn set_share(share: f64) -> Result<(), BacklightError> {
    let Some(backlight) = read_first()? else {
        return Ok(());
    };
    let top = backlight.max_brightness;
    let wanted = py::round(share.clamp(0.0, 1.0) * top as f64).max(floor_of(top));
    brightnessctl(&[
        "-q".into(),
        "-d".into(),
        backlight.name,
        "set".into(),
        wanted.to_string(),
    ])
}
