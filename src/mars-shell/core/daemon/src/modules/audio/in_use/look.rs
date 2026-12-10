use std::time::Duration;

use tokio::task::{self, JoinSet};
use tokio::time;

use super::super::effects;
use super::reading::Reading;
use super::who::{self, Facts};
use crate::util::process_stat::{self, Ancestor};
use crate::util::user_manager::UserManager;
use crate::util::viewers::Use;

const PULSE_UNIT: &str = "pipewire-pulse.service";
const OWN_UNITS: [&str; 3] = [
    "mars-microphone.service",
    "mars-link.service",
    "mars-dictate.service",
];
const ANSWER_WITHIN: Duration = Duration::from_secs(1);

#[derive(Debug, Default)]
struct MainPids {
    pulse: Option<u32>,
    own: Vec<u32>,
}

#[derive(Debug, Default)]
pub(super) struct Look {
    pub uses: Vec<Use>,
    pub listed_readers: Vec<u32>,
}

pub(super) async fn look(readings: Vec<Reading>) -> Look {
    let facts = facts(&readings).await;
    let mut look = Look::default();
    for reading in &readings {
        let Some(viewer) = who::viewer_of(who::who(reading, &facts)).await else {
            continue;
        };
        look.listed_readers.push(reading.node);
        if !look.uses.iter().any(|known| known.viewer.key == viewer.key) {
            look.uses.push(Use {
                viewer,
                on: Vec::new(),
            });
        }
    }
    look
}

async fn facts(readings: &[Reading]) -> Facts {
    let mains = main_pids().await;
    let clients: Vec<u32> = readings
        .iter()
        .filter_map(|reading| reading.client_pid)
        .filter(|pid| Some(*pid) != mains.pulse)
        .collect();
    let MainPids { pulse, own } = mains;
    task::spawn_blocking(move || Facts {
        pulse,
        own: own.into_iter().filter_map(started).collect(),
        lineages: clients
            .into_iter()
            .map(|pid| (pid, process_stat::lineage(pid)))
            .collect(),
    })
    .await
    .expect("reading /proc never panics")
}

fn started(pid: u32) -> Option<Ancestor> {
    let stat = process_stat::of(pid)?;
    Some(Ancestor {
        pid,
        started: stat.started,
    })
}

async fn main_pids() -> MainPids {
    let Ok(Ok(manager)) = time::timeout(ANSWER_WITHIN, UserManager::shared()).await else {
        return MainPids::default();
    };
    let own_units = OWN_UNITS
        .iter()
        .map(ToString::to_string)
        .chain(effects::microphone_units());
    let mut own_asked = JoinSet::new();
    for unit in own_units {
        own_asked.spawn(async move { running_main_pid(manager, &unit).await });
    }
    let pulse = running_main_pid(manager, PULSE_UNIT).await;
    let own = own_asked.join_all().await;
    MainPids {
        pulse,
        own: own.into_iter().flatten().collect(),
    }
}

async fn running_main_pid(manager: &UserManager, unit: &str) -> Option<u32> {
    let answer = time::timeout(ANSWER_WITHIN, manager.main_pid(unit)).await;
    answer.ok()?.ok().filter(|pid| *pid != 0)
}
