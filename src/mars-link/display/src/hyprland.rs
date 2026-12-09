use std::time::Duration;
use std::time::Instant;

use std::path::PathBuf;

use mars_link_pointer::Rect;
use serde::Deserialize;
use tokio::io::AsyncBufReadExt;

use crate::mode::OUTPUT_PREFIX;
use crate::pen::hyprland_device_name;
use crate::session::ScreenError;
use crate::session::ScreenPlan;
use crate::session::Screens;

const HYPRCTL: &str = "hyprctl";
const QUERY_LIMIT: Duration = Duration::from_secs(2);
const EVAL_LIMIT: Duration = Duration::from_secs(8);
const APPEAR_WAIT: Duration = Duration::from_secs(3);
const APPEAR_RETRY: Duration = Duration::from_millis(100);
const HANDLES: &str = "mars_link_displays";
const OK: &str = "ok";
const BIT_DEPTH: u32 = 8;
const ROTATED_TRANSFORMS: [u32; 4] = [1, 3, 5, 7];
const EVENT_SOCKET: &str = ".socket2.sock";
const RELOADED: &str = "configreloaded>>";

pub trait Run: Send + Sync {
    fn run(
        &self,
        arguments: &[&str],
        limit: Duration,
    ) -> impl Future<Output = Result<String, ScreenError>> + Send;
}

pub struct Hyprctl;

impl Run for Hyprctl {
    async fn run(&self, arguments: &[&str], limit: Duration) -> Result<String, ScreenError> {
        let mut command = tokio::process::Command::new(HYPRCTL);
        command.args(arguments).kill_on_drop(true);
        let output = tokio::time::timeout(limit, command.output())
            .await
            .map_err(|_| ScreenError::new(format!("hyprctl {} took too long", arguments[0])))?
            .map_err(|error| ScreenError::new(format!("hyprctl: {error}")))?;
        let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if !output.status.success() {
            return Err(ScreenError::new(format!(
                "hyprctl {}: {text}",
                arguments[0]
            )));
        }
        Ok(text)
    }
}

pub struct Hyprland<R: Run> {
    runner: R,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Monitor {
    name: String,
    width: i32,
    height: i32,
    x: i32,
    y: i32,
    scale: f64,
    transform: u32,
    #[serde(default)]
    disabled: bool,
}

impl Monitor {
    fn logical(&self) -> Rect {
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        let (width, height) = if ROTATED_TRANSFORMS.contains(&self.transform) {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        };
        Rect {
            x: self.x,
            y: self.y,
            width: logical(width, scale),
            height: logical(height, scale),
        }
    }
}

fn logical(px: i32, scale: f64) -> i32 {
    let scaled = (f64::from(px) / scale).round();
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a screen side in logical px fits an i32"
    )]
    let whole = scaled as i32;
    whole
}

fn quoted(text: &str) -> String {
    format!("{text:?}")
}

#[must_use]
pub fn workspace_lua(plan: &ScreenPlan) -> String {
    let name = quoted(&plan.name);
    let workspace = quoted(&plan.workspace.to_string());
    format!(
        "{HANDLES} = {HANDLES} or {{}}\n\
         local old = {HANDLES}[{name}]\n\
         if old then pcall(old.set_enabled, old, false) end\n\
         {HANDLES}[{name}] = hl.workspace_rule({{ workspace = {workspace}, monitor = {name}, default = true }})"
    )
}

#[must_use]
pub fn monitor_lua(plan: &ScreenPlan) -> String {
    let (x, y) = plan.position;
    format!(
        "hl.monitor({{ output = {}, mode = {}, position = {}, scale = {}, transform = 0, bitdepth = {BIT_DEPTH} }})",
        quoted(&plan.name),
        quoted(&plan.mode.mode_text()),
        quoted(&format!("{x}x{y}")),
        plan.mode.scale(),
    )
}

#[must_use]
pub fn pen_lua(plan: &ScreenPlan) -> String {
    format!(
        "hl.device({{ name = {}, output = {} }})",
        quoted(&hyprland_device_name(&plan.name)),
        quoted(&plan.name),
    )
}

#[must_use]
pub fn forget_workspace_lua(name: &str) -> String {
    let name = quoted(name);
    format!(
        "local old = ({HANDLES} or {{}})[{name}]\n\
         if old then pcall(old.set_enabled, old, false); {HANDLES}[{name}] = nil end"
    )
}

impl<R: Run> Hyprland<R> {
    pub fn new(runner: R) -> Self {
        Hyprland { runner }
    }

    async fn eval(&self, code: &str) -> Result<(), ScreenError> {
        let answer = self.runner.run(&["eval", code], EVAL_LIMIT).await?;
        if answer != OK {
            return Err(ScreenError::new(format!(
                "Hyprland refused the rule: {answer}"
            )));
        }
        Ok(())
    }

    async fn monitors(&self) -> Result<Vec<Monitor>, ScreenError> {
        let text = self
            .runner
            .run(&["-j", "monitors", "all"], QUERY_LIMIT)
            .await?;
        serde_json::from_str(&text)
            .map_err(|error| ScreenError::new(format!("Hyprland's monitor list: {error}")))
    }

    async fn exists(&self, name: &str) -> Result<bool, ScreenError> {
        Ok(self
            .monitors()
            .await?
            .iter()
            .any(|monitor| monitor.name == name))
    }

    async fn wait_until_shown(&self, name: &str) -> Result<(), ScreenError> {
        let started = Instant::now();
        while !self.exists(name).await? {
            if started.elapsed() >= APPEAR_WAIT {
                return Err(ScreenError::new(format!(
                    "{name} never appeared in Hyprland"
                )));
            }
            tokio::time::sleep(APPEAR_RETRY).await;
        }
        Ok(())
    }
}

impl<R: Run> Hyprland<R> {
    pub async fn screens(&self) -> Result<Vec<Rect>, ScreenError> {
        Ok(self
            .monitors()
            .await?
            .iter()
            .filter(|monitor| !monitor.disabled)
            .map(Monitor::logical)
            .collect())
    }

    pub async fn cursor_to(&self, x: f64, y: f64) -> Result<(), ScreenError> {
        let dispatch = format!("hl.dsp.cursor.move({{ x = {x:.0}, y = {y:.0} }})");
        self.runner
            .run(&["dispatch", &dispatch], QUERY_LIMIT)
            .await
            .map(drop)
    }

    pub async fn sweep(&self) {
        let Ok(monitors) = self.monitors().await else {
            return;
        };
        for monitor in monitors
            .iter()
            .filter(|monitor| monitor.name.starts_with(OUTPUT_PREFIX))
        {
            log::info!("removing {}, left over from an earlier run", monitor.name);
            if let Err(error) = self.hide(&monitor.name).await {
                log::warn!("{} stays: {error}", monitor.name);
            }
        }
    }
}

pub async fn watch_reloads(reloaded: impl Fn() + Send) {
    let Some(path) = event_socket() else {
        log::info!("not inside Hyprland: its reloads aren't followed");
        return;
    };
    let stream = match tokio::net::UnixStream::connect(&path).await {
        Ok(stream) => stream,
        Err(error) => {
            log::warn!("Hyprland's events: {error}");
            return;
        }
    };
    let mut lines = tokio::io::BufReader::new(stream).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        if line.starts_with(RELOADED) {
            reloaded();
        }
    }
}

fn event_socket() -> Option<PathBuf> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")?;
    let instance = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
    Some(
        PathBuf::from(runtime)
            .join("hypr")
            .join(instance)
            .join(EVENT_SOCKET),
    )
}

impl<R: Run> Screens for Hyprland<R> {
    async fn show(&self, plan: &ScreenPlan) -> Result<(), ScreenError> {
        self.eval(&workspace_lua(plan)).await?;
        self.eval(&monitor_lua(plan)).await?;
        if !self.exists(&plan.name).await? {
            self.runner
                .run(&["output", "create", "headless", &plan.name], QUERY_LIMIT)
                .await?;
            self.wait_until_shown(&plan.name).await?;
        }
        self.eval(&monitor_lua(plan)).await?;
        if let Err(error) = self.eval(&pen_lua(plan)).await {
            log::warn!("the pen isn't bound to {}: {error}", plan.name);
        }
        Ok(())
    }

    async fn change(&self, plan: &ScreenPlan) -> Result<(), ScreenError> {
        self.eval(&monitor_lua(plan)).await
    }

    async fn hide(&self, name: &str) -> Result<(), ScreenError> {
        let removed = if self.exists(name).await? {
            self.runner
                .run(&["output", "remove", name], QUERY_LIMIT)
                .await
                .map(drop)
        } else {
            Ok(())
        };
        self.eval(&forget_workspace_lua(name)).await?;
        removed
    }

    async fn others(&self, name: &str) -> Result<Vec<Rect>, ScreenError> {
        Ok(self
            .monitors()
            .await?
            .iter()
            .filter(|monitor| monitor.name != name && !monitor.disabled)
            .map(Monitor::logical)
            .collect())
    }
}

#[cfg(test)]
mod tests;
