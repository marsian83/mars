use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use thiserror::Error;
use tokio::time::Instant;

use super::super::pw::Model;
use super::super::tool::ToolError;
use super::graph::Graph;

mod conf;
mod direction;
mod system;

use conf::{effects_text, front_device, front_text, hear_text};
use direction::{Part, Slot};
use system::{aim, remove_conf, set_live, systemctl, write_atomically};

pub(super) use direction::Direction;
pub(crate) use direction::microphone_units;
pub(super) use system::switch_off;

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
