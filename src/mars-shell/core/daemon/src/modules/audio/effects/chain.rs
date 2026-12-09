use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process;
use std::time::Duration;

use thiserror::Error;
use tokio::time::Instant;

use super::super::pw::Model;
use super::super::tool::{self, ToolError};
use super::graph::{self, Graph};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Direction {
    Output,
    Input,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    First,
    Second,
}

impl Slot {
    fn other(self) -> Slot {
        match self {
            Slot::First => Slot::Second,
            Slot::Second => Slot::First,
        }
    }

    fn suffix(self) -> &'static str {
        match self {
            Slot::First => "a",
            Slot::Second => "b",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Front,
    Effects(Slot),
    Hear,
}

impl Direction {
    fn name(self) -> &'static str {
        match self {
            Direction::Output => "output",
            Direction::Input => "input",
        }
    }

    fn instance(self, part: Part) -> String {
        let name = self.name();
        match part {
            Part::Front => name.to_string(),
            Part::Effects(slot) => format!("{name}-{}", slot.suffix()),
            Part::Hear => format!("{name}-hear"),
        }
    }

    fn node(self, part: Part) -> String {
        format!("mars-sound.{}", self.instance(part))
    }

    fn effects_name(self) -> String {
        format!("mars-sound.{}.effects", self.name())
    }

    fn unit(self, part: Part) -> String {
        format!("mars-sound-chain@{}.service", self.instance(part))
    }
}

const FILTERS_METADATA: &str = "filters";
const SWITCHED_OFF: &str = "filter.smart.disabled";
const AIMED_AT: &str = "filter.smart.target";
const RUNNING: i32 = 3;
const QUIET: Duration = Duration::from_secs(1);
const QUIET_LIMIT: Duration = Duration::from_secs(5);

const LADSPA_DIR: &str = "/usr/lib/ladspa";

#[derive(Debug, Error)]
pub(super) enum ChainError {
    #[error("writing {}: {source}", path.display())]
    Write { path: PathBuf, source: io::Error },
    #[error(transparent)]
    Tool(#[from] ToolError),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Wanted {
    pub device: String,
    pub graph: Graph,
    pub hear: bool,
}

struct Front {
    device: String,
    on: bool,
    settled: Option<(String, bool)>,
}

pub(super) struct Chain {
    direction: Direction,
    dir: PathBuf,
    front: Option<Front>,
    slot: Slot,
    running: Option<Wanted>,
    switched_on: Option<String>,
    stale: Option<String>,
    replacing: Option<Slot>,
    resting: Vec<(Slot, Instant)>,
    hearing: bool,
    checked_after_start: bool,
}

#[must_use]
pub(super) fn missing_plugins(graph: &Graph) -> Vec<&'static str> {
    let mut missing: Vec<&'static str> = graph
        .ladspa_files()
        .filter(|file| !Path::new(LADSPA_DIR).join(format!("{file}.so")).exists())
        .collect();
    missing.sort_unstable();
    missing.dedup();
    missing
}

#[must_use]
pub(super) fn node_named(model: &Model, name: &str) -> Option<u32> {
    model
        .nodes
        .iter()
        .find(|(_, node)| node.props.get("node.name").map(String::as_str) == Some(name))
        .map(|(&id, _)| id)
}

const CONF_HEAD: &str = "context.properties = { log.level = 0 }
context.spa-libs = {
  audio.convert.* = audioconvert/libspa-audioconvert
  support.* = support/libspa-support
}
context.modules = [
  { name = libpipewire-module-rt flags = [ ifexists nofail ] }
  { name = libpipewire-module-protocol-native }
  { name = libpipewire-module-client-node }
  { name = libpipewire-module-adapter }
";

fn smart(direction: Direction, part: Part, device: &str) -> String {
    let (media_class, channels) = match direction {
        Direction::Output => ("Audio/Sink", "FL FR"),
        Direction::Input => ("Audio/Source", "MONO"),
    };
    let node = graph::quoted(&direction.node(part));
    let device = graph::quoted(device);
    let placed = if matches!(part, Part::Effects(_)) {
        format!(
            "filter.smart.name = {} filter.smart.after = [ {} ] {SWITCHED_OFF} = true",
            graph::quoted(&direction.effects_name()),
            graph::quoted(&direction.node(Part::Front)),
        )
    } else if direction == Direction::Input {
        format!("filter.smart.name = {node} filter.smart.targetable = true")
    } else {
        format!("filter.smart.name = {node}")
    };
    format!(
        "node.name = {node} media.class = {media_class} audio.position = [ {channels} ]
        filter.smart = true {placed}
        filter.smart.target = {{ node.name = {device} }}"
    )
}

fn inner(direction: Direction, part: Part) -> String {
    let side = match direction {
        Direction::Output => "playback",
        Direction::Input => "capture",
    };
    let channels = match direction {
        Direction::Output => "audio.position = [ FL FR ] stream.dont-remix = true",
        Direction::Input => "audio.position = [ MONO ]",
    };
    format!(
        "node.name = {} node.passive = true {channels}",
        graph::quoted(&format!("{}.{side}", direction.node(part)))
    )
}

fn sides(direction: Direction, part: Part, device: &str) -> (String, String) {
    let outer = smart(direction, part, device);
    let inner = inner(direction, part);
    match direction {
        Direction::Output => (outer, inner),
        Direction::Input => (inner, outer),
    }
}

fn front_text(direction: Direction, device: &str) -> String {
    let (capture, playback) = sides(direction, Part::Front, device);
    format!(
        "{CONF_HEAD}  {{ name = libpipewire-module-loopback
    args = {{
      node.description = \"Sound effects\"
      capture.props = {{ {capture} }}
      playback.props = {{ {playback} }}
    }}
  }}
]
"
    )
}

fn effects_text(direction: Direction, slot: Slot, wanted: &Wanted) -> String {
    let (capture, playback) = sides(direction, Part::Effects(slot), &wanted.device);
    format!(
        "{CONF_HEAD}  {{ name = libpipewire-module-filter-chain
    args = {{
      node.description = \"Sound effects chain\"
      media.name = \"Sound effects\"
      filter.graph = {graph}
      capture.props = {{ {capture} }}
      playback.props = {{ {playback} }}
    }}
  }}
]
",
        graph = wanted.graph.spa_json(),
    )
}

fn hear_text(direction: Direction) -> String {
    let node = direction.node(Part::Hear);
    format!(
        "{CONF_HEAD}  {{ name = libpipewire-module-loopback
    args = {{
      node.description = \"Hear yourself\"
      capture.props = {{ node.name = {} target.object = {} audio.position = [ MONO ] }}
      playback.props = {{ node.name = {} audio.position = [ MONO ] }}
    }}
  }}
]
",
        graph::quoted(&node),
        graph::quoted(&direction.node(Part::Front)),
        graph::quoted(&format!("{node}.playback")),
    )
}

fn front_device(text: &str) -> Option<&str> {
    const TARGET: &str = "filter.smart.target = { node.name = \"";
    let start = text.find(TARGET)? + TARGET.len();
    let length = text[start..].find('"')?;
    Some(&text[start..start + length])
}

fn write_atomically(path: &Path, text: &str) -> Result<(), ChainError> {
    let failed = |source| ChainError::Write {
        path: path.to_path_buf(),
        source,
    };
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(failed)?;
    }
    let temporary = path.with_extension(format!("{}.tmp", process::id()));
    fs::write(&temporary, text).map_err(failed)?;
    fs::rename(&temporary, path).map_err(failed)
}

fn remove_conf(path: &Path) -> Result<(), ChainError> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(ChainError::Write {
            path: path.to_path_buf(),
            source: e,
        }),
        _ => Ok(()),
    }
}

async fn systemctl(verb: &str, unit: String) -> Result<(), ToolError> {
    tool::run("systemctl", &["--user".into(), verb.into(), unit]).await
}

pub(super) async fn switch_off(node: u32, off: bool) -> Result<(), ToolError> {
    tool::run(
        "pw-metadata",
        &[
            "-n".into(),
            FILTERS_METADATA.into(),
            node.to_string(),
            SWITCHED_OFF.into(),
            off.to_string(),
            "Spa:String:JSON".into(),
        ],
    )
    .await
}

async fn aim(node: u32, device: &str) -> Result<(), ToolError> {
    tool::run(
        "pw-metadata",
        &[
            "-n".into(),
            FILTERS_METADATA.into(),
            node.to_string(),
            AIMED_AT.into(),
            format!("{{ \"node.name\": {} }}", graph::quoted(device)),
            "Spa:String:JSON".into(),
        ],
    )
    .await
}

async fn set_live(node: u32, changed: &[(String, f64)]) -> Result<(), ToolError> {
    let params: Vec<String> = changed
        .iter()
        .map(|(port, value)| format!("{} {}", graph::quoted(port), graph::number(*value)))
        .collect();
    let props = format!("{{ params = [ {} ] }}", params.join(" "));
    tool::run(
        "pw-cli",
        &["set-param".into(), node.to_string(), "Props".into(), props],
    )
    .await
}

impl Chain {
    pub(super) fn new(direction: Direction, dir: &Path) -> Chain {
        Chain {
            direction,
            dir: dir.to_path_buf(),
            front: None,
            slot: Slot::First,
            running: None,
            switched_on: None,
            stale: None,
            replacing: None,
            resting: Vec::new(),
            hearing: false,
            checked_after_start: false,
        }
    }

    #[must_use]
    pub(super) fn running(&self) -> Option<&Wanted> {
        self.running.as_ref()
    }

    #[must_use]
    pub(super) fn live_node(&self, model: &Model) -> Option<u32> {
        self.running.as_ref()?;
        if self.switched_on.is_some() {
            return self.node(Part::Effects(self.slot), model);
        }
        self.node(Part::Effects(self.replacing?), model)
    }

    #[must_use]
    pub(super) fn retires_at(&self) -> Option<Instant> {
        let now = Instant::now();
        self.resting
            .iter()
            .filter_map(|&(_, since)| {
                [since + QUIET, since + QUIET_LIMIT]
                    .into_iter()
                    .find(|&at| at > now)
            })
            .min()
    }

    fn node(&self, part: Part, model: &Model) -> Option<u32> {
        node_named(model, &self.direction.node(part))
    }

    fn serial(&self, part: Part, model: &Model) -> Option<String> {
        let node = model.nodes.get(&self.node(part, model)?)?;
        node.props.get("object.serial").cloned()
    }

    fn playing(&self, part: Part, model: &Model) -> bool {
        self.node(part, model)
            .and_then(|id| model.nodes.get(&id))
            .is_some_and(|node| node.state == RUNNING)
    }

    fn conf(&self, part: Part) -> PathBuf {
        self.dir
            .join(format!("{}.conf", self.direction.instance(part)))
    }

    fn on_disk(&self, part: Part) -> Option<String> {
        fs::read_to_string(self.conf(part)).ok()
    }

    fn resting(&self, slot: Slot) -> bool {
        self.resting.iter().any(|&(rested, _)| rested == slot)
    }

    pub(super) async fn apply(
        &mut self,
        wanted: Option<Wanted>,
        model: &Model,
    ) -> Result<(), ChainError> {
        if !self.checked_after_start {
            self.checked_after_start = true;
            return self.adopt(wanted, model).await;
        }
        self.retire_rested(model).await?;
        self.settle_front(model).await?;
        self.switch_on_once_up(model).await?;
        let Some(wanted) = wanted else {
            return self.stop(model).await;
        };
        self.hear(wanted.hear).await?;
        self.keep_front(&wanted.device, model).await?;
        if self.running.as_ref() == Some(&wanted) {
            return Ok(());
        }
        let only_values = self.running.as_ref().is_some_and(|running| {
            running.device == wanted.device && running.graph.same_shape(&wanted.graph)
        });
        let current = self.node(Part::Effects(self.slot), model);
        match (only_values, current, &self.running) {
            (true, Some(node), Some(running)) => {
                let changed = wanted.graph.controls_changed_since(&running.graph);
                write_atomically(
                    &self.conf(Part::Effects(self.slot)),
                    &effects_text(self.direction, self.slot, &wanted),
                )?;
                if !changed.is_empty() {
                    set_live(node, &changed).await?;
                }
            }
            (true, None, Some(_)) => self.start_in(self.slot, &wanted, model).await?,
            (_, _, None) => {
                let free = [self.slot, self.slot.other()]
                    .into_iter()
                    .find(|&slot| !self.resting(slot));
                let Some(slot) = free else {
                    return Ok(());
                };
                self.start_in(slot, &wanted, model).await?;
            }
            _ if self.replacing.is_some() => self.start_in(self.slot, &wanted, model).await?,
            _ if self.resting(self.slot.other()) => return Ok(()),
            _ => {
                let old = self.slot;
                self.start_in(old.other(), &wanted, model).await?;
                self.replacing = Some(old);
            }
        }
        self.running = Some(wanted);
        self.switch_on_once_up(model).await
    }

    async fn adopt(&mut self, wanted: Option<Wanted>, model: &Model) -> Result<(), ChainError> {
        self.hearing = self.on_disk(Part::Hear).is_some();
        if let Some(text) = self.on_disk(Part::Front) {
            match front_device(&text) {
                Some(device) if text == front_text(self.direction, device) => {
                    self.front = Some(Front {
                        device: device.to_string(),
                        on: false,
                        settled: None,
                    });
                    systemctl("start", self.direction.unit(Part::Front)).await?;
                }
                _ => self.retire_part(Part::Front).await?,
            }
        }
        let Some(wanted) = wanted else {
            for slot in [Slot::First, Slot::Second] {
                if self.on_disk(Part::Effects(slot)).is_some() {
                    self.rest(slot, model).await?;
                }
            }
            return self.stop(model).await;
        };
        self.hear(wanted.hear).await?;
        self.keep_front(&wanted.device, model).await?;
        let matching = |slot: Slot| {
            self.on_disk(Part::Effects(slot)).as_deref()
                == Some(effects_text(self.direction, slot, &wanted).as_str())
        };
        let kept = [Slot::First, Slot::Second]
            .into_iter()
            .find(|&s| matching(s));
        if let Some(slot) = kept {
            self.slot = slot;
            if self.on_disk(Part::Effects(slot.other())).is_some() {
                self.rest(slot.other(), model).await?;
            }
            systemctl("start", self.direction.unit(Part::Effects(slot))).await?;
        } else if let Some(old) = [Slot::First, Slot::Second]
            .into_iter()
            .find(|&s| self.on_disk(Part::Effects(s)).is_some())
        {
            self.start_in(old.other(), &wanted, model).await?;
            self.replacing = Some(old);
        } else {
            self.start_in(Slot::First, &wanted, model).await?;
        }
        self.running = Some(wanted);
        self.switch_on_once_up(model).await
    }

    async fn keep_front(&mut self, device: &str, model: &Model) -> Result<(), ChainError> {
        let conf = self.conf(Part::Front);
        let text = front_text(self.direction, device);
        if let Some(front) = self.front.as_mut() {
            if front.device != device {
                write_atomically(&conf, &text)?;
                front.device = device.to_string();
                front.settled = None;
            }
            front.on = true;
        } else {
            write_atomically(&conf, &text)?;
            systemctl("restart", self.direction.unit(Part::Front)).await?;
            self.front = Some(Front {
                device: device.to_string(),
                on: true,
                settled: None,
            });
        }
        self.settle_front(model).await
    }

    async fn settle_front(&mut self, model: &Model) -> Result<(), ChainError> {
        let node = self.node(Part::Front, model);
        let serial = self.serial(Part::Front, model);
        let (Some(front), Some(node), Some(serial)) = (self.front.as_mut(), node, serial) else {
            return Ok(());
        };
        let known = front
            .settled
            .as_ref()
            .is_some_and(|(aimed, _)| *aimed == serial);
        if known
            && front
                .settled
                .as_ref()
                .is_some_and(|(_, on)| *on == front.on)
        {
            return Ok(());
        }
        if !known {
            aim(node, &front.device).await?;
        }
        switch_off(node, !front.on).await?;
        front.settled = Some((serial, front.on));
        Ok(())
    }

    async fn start_in(
        &mut self,
        slot: Slot,
        wanted: &Wanted,
        model: &Model,
    ) -> Result<(), ChainError> {
        let part = Part::Effects(slot);
        write_atomically(
            &self.conf(part),
            &effects_text(self.direction, slot, wanted),
        )?;
        self.stale = self.serial(part, model);
        systemctl("restart", self.direction.unit(part)).await?;
        self.slot = slot;
        self.switched_on = None;
        Ok(())
    }

    async fn switch_on_once_up(&mut self, model: &Model) -> Result<(), ChainError> {
        if self.running.is_none() {
            return Ok(());
        }
        let part = Part::Effects(self.slot);
        let serial = self.serial(part, model);
        if self.switched_on.is_some() && self.switched_on == serial {
            return Ok(());
        }
        self.switched_on = None;
        let (Some(node), Some(serial)) = (self.node(part, model), serial) else {
            return Ok(());
        };
        if self.stale.as_ref() == Some(&serial) {
            return Ok(());
        }
        switch_off(node, false).await?;
        self.switched_on = Some(serial);
        if let Some(old) = self.replacing.take() {
            self.rest(old, model).await?;
        }
        Ok(())
    }

    async fn rest(&mut self, slot: Slot, model: &Model) -> Result<(), ChainError> {
        if !self.resting(slot) {
            self.resting.push((slot, Instant::now()));
        }
        if let Some(node) = self.node(Part::Effects(slot), model) {
            switch_off(node, true).await?;
        }
        Ok(())
    }

    async fn retire_rested(&mut self, model: &Model) -> Result<(), ChainError> {
        for (slot, since) in self.resting.clone() {
            let quiet = !self.playing(Part::Effects(slot), model);
            if (quiet && since.elapsed() >= QUIET) || since.elapsed() >= QUIET_LIMIT {
                self.retire(slot).await?;
            }
        }
        Ok(())
    }

    async fn retire(&mut self, slot: Slot) -> Result<(), ChainError> {
        self.resting.retain(|&(rested, _)| rested != slot);
        self.retire_part(Part::Effects(slot)).await
    }

    async fn retire_part(&self, part: Part) -> Result<(), ChainError> {
        remove_conf(&self.conf(part))?;
        systemctl("stop", self.direction.unit(part)).await?;
        Ok(())
    }

    async fn stop(&mut self, model: &Model) -> Result<(), ChainError> {
        self.hear(false).await?;
        if self.running.take().is_some() {
            if let Some(live) = self.replacing.take() {
                self.retire(self.slot).await?;
                self.slot = live;
            }
            self.switched_on = None;
            self.rest(self.slot, model).await?;
        }
        if let Some(front) = self.front.as_mut() {
            front.on = false;
        }
        self.settle_front(model).await
    }

    async fn hear(&mut self, on: bool) -> Result<(), ChainError> {
        if self.direction != Direction::Input || on == self.hearing {
            return Ok(());
        }
        if on {
            write_atomically(&self.conf(Part::Hear), &hear_text(self.direction))?;
            systemctl("restart", self.direction.unit(Part::Hear)).await?;
        } else {
            self.retire_part(Part::Hear).await?;
        }
        self.hearing = on;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
