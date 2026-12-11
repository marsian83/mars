use std::collections::HashMap;

use super::reading::Reading;
use crate::util::process_stat::Ancestor;
use crate::util::viewers::Viewer;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Who {
    Own,
    PassedOn,
    Process(u32),
    Claimed {
        pid: Option<u32>,
        name: Option<String>,
    },
    Unknown,
}

#[derive(Debug, Default)]
pub(super) struct Facts {
    pub pulse: Option<u32>,
    pub own: Vec<Ancestor>,
    pub lineages: HashMap<u32, Vec<Ancestor>>,
}

#[must_use]
pub(super) fn who(reading: &Reading, facts: &Facts) -> Who {
    let Some(pid) = reading.client_pid else {
        return Who::Unknown;
    };
    if facts.pulse == Some(pid) {
        if reading.feeds_a_source {
            return Who::PassedOn;
        }
        return Who::Claimed {
            pid: reading.claimed_pid,
            name: reading.claimed_name.clone(),
        };
    }
    let lineage = facts.lineages.get(&pid).map_or(&[][..], Vec::as_slice);
    if lineage.iter().any(|ancestor| facts.own.contains(ancestor)) {
        return Who::Own;
    }
    Who::Process(pid)
}

pub(super) async fn viewer_of(who: Who) -> Option<Viewer> {
    let viewer = match who {
        Who::Own | Who::PassedOn => return None,
        Who::Process(pid) => Viewer::of_process(pid).await,
        Who::Claimed { pid, name } => claimed(pid, name).await,
        Who::Unknown => None,
    };
    Some(viewer.unwrap_or_else(Viewer::unknown))
}

async fn claimed(pid: Option<u32>, name: Option<String>) -> Option<Viewer> {
    if let Some(pid) = pid
        && let Some(viewer) = Viewer::of_process(pid).await
    {
        return Some(viewer);
    }
    name.map(|name| Viewer::named(name, None))
}
