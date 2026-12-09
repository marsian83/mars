use std::collections::BTreeMap;

use super::read::Net;

const NO_SIGNAL_DBM: f64 = -200.0;

#[derive(PartialEq, Eq)]
struct HeardNetworks {
    all: Vec<String>,
    with_level: Vec<String>,
}

#[derive(Default)]
pub(crate) struct Order {
    heard: Option<HeardNetworks>,
    place: BTreeMap<String, usize>,
}

impl Order {
    pub(super) fn place_of(&self, net: &Net) -> usize {
        self.place.get(&net.path).copied().unwrap_or(usize::MAX)
    }

    pub(super) fn sort_again_if_heard_changed(&mut self, others: &[&Net]) {
        let mut all: Vec<String> = others.iter().map(|n| n.path.clone()).collect();
        let mut with_level: Vec<String> = others
            .iter()
            .filter(|n| n.dbm.is_some())
            .map(|n| n.path.clone())
            .collect();
        all.sort_unstable();
        with_level.sort_unstable();
        let heard = HeardNetworks { all, with_level };
        if self.heard.as_ref() == Some(&heard) {
            return;
        }
        self.heard = Some(heard);
        let mut strongest_first = others.to_vec();
        strongest_first.sort_by(|a, b| {
            b.dbm
                .unwrap_or(NO_SIGNAL_DBM)
                .total_cmp(&a.dbm.unwrap_or(NO_SIGNAL_DBM))
        });
        self.place = strongest_first
            .iter()
            .enumerate()
            .map(|(place, n)| (n.path.clone(), place))
            .collect();
    }
}
