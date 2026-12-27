use std::collections::BTreeSet;
use std::io;
use std::time::Duration;

use tokio::task::{self, JoinHandle};
use tokio::time;

use super::super::disks::{Disk, Machine};
use crate::util::disk_space::DiskSpace;
use crate::util::system_root::system_root;
use crate::util::xdg;

const LOOK_WITHIN: Duration = Duration::from_secs(5);

type Spaces = Vec<(Disk, io::Result<DiskSpace>)>;

#[derive(Default)]
pub(super) struct SpaceLook {
    stuck: Option<JoinHandle<io::Result<Spaces>>>,
    told_unreadable: BTreeSet<String>,
}

#[must_use]
pub(in super::super) fn this_machine() -> Machine {
    Machine {
        root: system_root(),
        home: xdg::home(),
    }
}

fn read() -> io::Result<Spaces> {
    let spaces = this_machine().disks()?.into_iter().map(|disk| {
        let space = Machine::space(&disk);
        (disk, space)
    });
    Ok(spaces.collect())
}

impl SpaceLook {
    pub(super) async fn now(&mut self) -> anyhow::Result<Option<Vec<(Disk, Option<DiskSpace>)>>> {
        if self.stuck.as_ref().is_some_and(|look| !look.is_finished()) {
            return Ok(None);
        }
        self.stuck = None;
        let mut look = task::spawn_blocking(read);
        let Ok(spaces) = time::timeout(LOOK_WITHIN, &mut look).await else {
            log::warn!("storage: a disk doesn't say how much room it has; waiting for it");
            self.stuck = Some(look);
            return Ok(None);
        };
        match spaces? {
            Ok(spaces) => Ok(Some(self.readable(spaces))),
            Err(error) => {
                self.say_once("the mount table", &error);
                Ok(None)
            }
        }
    }

    fn readable(&mut self, spaces: Spaces) -> Vec<(Disk, Option<DiskSpace>)> {
        spaces
            .into_iter()
            .map(|(disk, space)| {
                let space = space
                    .inspect_err(|error| self.say_once(&disk.source, error))
                    .ok();
                (disk, space)
            })
            .collect()
    }

    fn say_once(&mut self, what: &str, error: &io::Error) {
        if self.told_unreadable.insert(what.to_string()) {
            log::warn!("storage: {what} can't be read: {error}");
        }
    }
}
