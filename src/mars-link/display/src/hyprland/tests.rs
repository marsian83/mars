use std::sync::Mutex;

use mars_link_pointer::Display;

use super::*;
use crate::mode::OutputMode;

#[derive(Default)]
struct FakeHyprctl {
    calls: Mutex<Vec<String>>,
    outputs: Mutex<Vec<String>>,
}

impl Run for FakeHyprctl {
    async fn run(&self, arguments: &[&str], _: Duration) -> Result<String, ScreenError> {
        let call = match arguments {
            ["eval", code] => format!("eval {}", code.lines().last().unwrap_or_default()),
            other => other.join(" "),
        };
        self.calls.lock().expect("calls").push(call);
        let mut outputs = self.outputs.lock().expect("outputs");
        match arguments {
            ["output", "create", "headless", name] => outputs.push((*name).to_owned()),
            ["output", "remove", name] => outputs.retain(|output| output != name),
            ["-j", "monitors", "all"] => {
                let monitors: Vec<String> = std::iter::once("eDP-1".to_owned())
                        .chain(outputs.iter().cloned())
                        .map(|name| {
                            format!(
                                r#"{{"name": "{name}", "width": 2880, "height": 1800, "x": 0, "y": 0, "scale": 1.6, "transform": 0, "disabled": false}}"#
                            )
                        })
                        .collect();
                return Ok(format!("[{}]", monitors.join(",")));
            }
            _ => {}
        }
        Ok(OK.to_owned())
    }
}

fn plan() -> ScreenPlan {
    ScreenPlan {
        name: "MARSLINK-abc".to_owned(),
        workspace: 95,
        mode: OutputMode::for_display(&Display::new(2800, 1752, 0, 320).expect("valid")),
        position: (1800, 0),
    }
}

#[tokio::test]
async fn the_workspace_rule_comes_before_the_screen_and_the_screen_goes_cleanly() {
    let hyprland = Hyprland::new(FakeHyprctl::default());
    hyprland.show(&plan()).await.expect("shown");
    let others = hyprland.others("MARSLINK-abc").await.expect("listed");
    assert_eq!(
        others,
        vec![Rect {
            x: 0,
            y: 0,
            width: 1800,
            height: 1125
        }]
    );
    hyprland.hide("MARSLINK-abc").await.expect("hidden");
    hyprland
        .hide("MARSLINK-abc")
        .await
        .expect("hiding twice is fine");
    let calls = hyprland.runner.calls.lock().expect("calls").clone();
    let first_create = calls
        .iter()
        .position(|call| call.starts_with("output create"))
        .expect("created");
    let rule = calls
        .iter()
        .position(|call| call.contains("hl.workspace_rule"))
        .expect("a workspace rule");
    assert!(rule < first_create, "{calls:#?}");
    assert_eq!(
        calls
            .iter()
            .filter(|call| call.starts_with("output remove"))
            .count(),
        1,
        "{calls:#?}"
    );
    assert!(
        calls
            .last()
            .is_some_and(|call| call.contains("set_enabled")),
        "{calls:#?}"
    );
}

#[tokio::test]
async fn screens_are_every_enabled_monitor_and_the_cursor_moves_by_dispatch() {
    let hyprland = Hyprland::new(FakeHyprctl::default());
    hyprland.show(&plan()).await.expect("shown");
    assert_eq!(hyprland.screens().await.expect("listed").len(), 2);
    hyprland.cursor_to(1775.4, 600.6).await.expect("moved");
    let calls = hyprland.runner.calls.lock().expect("calls").clone();
    assert_eq!(
        calls.last().map(String::as_str),
        Some("dispatch hl.dsp.cursor.move({ x = 1775, y = 601 })")
    );
}

#[test]
fn rules_name_the_output_its_mode_place_and_scale() {
    assert_eq!(
        monitor_lua(&plan()),
        r#"hl.monitor({ output = "MARSLINK-abc", mode = "2800x1752@60", position = "1800x0", scale = 2, transform = 0, bitdepth = 8 })"#
    );
    assert_eq!(
        pen_lua(&plan()),
        r#"hl.device({ name = "mars-link-pen-marslink-abc", output = "MARSLINK-abc" })"#
    );
    assert!(workspace_lua(&plan()).contains(
        r#"hl.workspace_rule({ workspace = "95", monitor = "MARSLINK-abc", default = true })"#
    ));
}

#[test]
fn a_turned_monitor_swaps_its_logical_sides() {
    let monitor = Monitor {
        name: "DP-1".to_owned(),
        width: 3840,
        height: 2160,
        x: 10,
        y: 20,
        scale: 2.0,
        transform: 1,
        disabled: false,
    };
    assert_eq!(
        monitor.logical(),
        Rect {
            x: 10,
            y: 20,
            width: 1080,
            height: 1920
        }
    );
}
