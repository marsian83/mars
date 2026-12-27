use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;
use tokio::time;

use super::values::{Cursor, RightClick, TextSize, Values};

const GHOSTTY: &str = "ghostty";
const SHOW_CONFIG: &str = "+show-config";
const SANDBOX: &str = "bwrap";
const ASK_LIMIT: Duration = Duration::from_secs(5);
const SECONDS_IN: [(&str, u64); 5] = [
    ("y", 31_536_000),
    ("w", 604_800),
    ("d", 86_400),
    ("h", 3_600),
    ("m", 60),
];

pub(super) async fn without_our_file(our_file: &Path) -> Option<Values> {
    let mut defaults = Command::new(GHOSTTY);
    defaults.args([SHOW_CONFIG, "--default"]);
    let (defaults, own) = tokio::join!(said(defaults), said(without(our_file)));
    let mut config = settings_in(&defaults?);
    config.extend(settings_in(&own?));
    Some(values_in(&config))
}

fn without(our_file: &Path) -> Command {
    if !our_file.exists() {
        let mut plain = Command::new(GHOSTTY);
        plain.arg(SHOW_CONFIG);
        return plain;
    }
    let mut hidden = Command::new(SANDBOX);
    hidden
        .args(["--dev-bind", "/", "/", "--ro-bind", "/dev/null"])
        .arg(our_file)
        .args([GHOSTTY, SHOW_CONFIG]);
    hidden
}

pub(super) async fn shown_config() -> Option<String> {
    let mut plain = Command::new(GHOSTTY);
    plain.arg(SHOW_CONFIG);
    said(plain).await
}

async fn said(mut command: Command) -> Option<String> {
    command
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let output = match time::timeout(ASK_LIMIT, command.output()).await {
        Ok(Ok(output)) if output.status.success() => output,
        Ok(Ok(output)) => {
            log::warn!("terminal: asking Ghostty: {}", output.status);
            return None;
        }
        Ok(Err(error)) => {
            log::warn!("terminal: asking Ghostty: {error}");
            return None;
        }
        Err(elapsed) => {
            log::warn!("terminal: asking Ghostty: {elapsed}");
            return None;
        }
    };
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn settings_in(shown: &str) -> HashMap<String, String> {
    shown
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once('=')?;
            let value = value.trim().trim_matches('"');
            Some((key.trim().to_string(), value.to_string()))
        })
        .collect()
}

fn values_in(config: &HashMap<String, String>) -> Values {
    let value = |key: &str| config.get(key).map(String::as_str);
    let mars = Values::MARS;
    Values {
        text_size: value("font-size")
            .and_then(|points| points.parse().ok())
            .map_or(mars.text_size, TextSize::of_points),
        cursor: value("cursor-style").map_or(mars.cursor, |style| {
            Cursor::named(style).unwrap_or(Cursor::Other)
        }),
        cursor_blink: value("cursor-style-blink")
            .map_or(mars.cursor_blink, |blink| blink != "false"),
        copy_on_select: value("copy-on-select").map_or(mars.copy_on_select, |target| {
            matches!(target, "both" | "clipboard")
        }),
        right_click: value("right-click-action").map_or(mars.right_click, RightClick::of_action),
        notify: value("notify-on-command-finish").map_or(mars.notify, |when| when != "never"),
        notify_after: value("notify-on-command-finish-after")
            .and_then(seconds_of)
            .unwrap_or(mars.notify_after),
        ask_before_closing: value("confirm-close-surface")
            .map_or(mars.ask_before_closing, |ask| ask != "false"),
    }
}

fn seconds_of(duration: &str) -> Option<u64> {
    let mut seconds = 0_u64;
    let mut rest = duration.trim();
    while !rest.is_empty() {
        let digits = rest.find(|c: char| !c.is_ascii_digit())?;
        let count: u64 = rest[..digits].parse().ok()?;
        rest = &rest[digits..];
        let unit_end = rest
            .find(|c: char| c.is_ascii_digit() || c == ' ')
            .unwrap_or(rest.len());
        let unit = &rest[..unit_end];
        let each = match unit {
            "s" => 1,
            "ms" | "us" | "µs" | "ns" => 0,
            _ => SECONDS_IN
                .iter()
                .find(|(name, _)| *name == unit)
                .map(|(_, seconds)| *seconds)?,
        };
        seconds = seconds.saturating_add(count.saturating_mul(each));
        rest = rest[unit_end..].trim_start();
    }
    Some(seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_ghostty_shows_becomes_the_pages_values() {
        let shown = "font-size = 12\ncursor-style = block_hollow\ncursor-style-blink = \n\
                     copy-on-select = both\nright-click-action = copy-or-paste\n\
                     notify-on-command-finish = never\nnotify-on-command-finish-after = 1m 30s\n\
                     confirm-close-surface = always\n";
        assert_eq!(
            values_in(&settings_in(shown)),
            Values {
                text_size: TextSize::Other,
                cursor: Cursor::Other,
                cursor_blink: true,
                copy_on_select: true,
                right_click: RightClick::Other,
                notify: false,
                notify_after: 90,
                ask_before_closing: true,
            }
        );
    }

    #[test]
    fn marss_values_are_the_ones_its_ghostty_config_has() {
        let config = include_str!("../../../../../../../ghostty/.config/ghostty/config");
        assert_eq!(values_in(&settings_in(config)), Values::MARS);
        for key in [
            "font-size",
            "cursor-style",
            "notify-on-command-finish-after",
        ] {
            assert!(settings_in(config).contains_key(key), "{key}");
        }
    }

    #[test]
    fn durations_add_up_their_parts() {
        assert_eq!(seconds_of("5s"), Some(5));
        assert_eq!(seconds_of("1h30m"), Some(5_400));
        assert_eq!(seconds_of("1m 500ms"), Some(60));
        assert_eq!(seconds_of("soon"), None);
    }
}
