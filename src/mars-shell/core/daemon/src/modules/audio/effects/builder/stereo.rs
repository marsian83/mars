use std::mem;

use super::super::graph::{Port, Source};
use super::{Builder, Channels, from_db};

const HALF: f64 = 0.5;

impl Builder {
    pub(super) fn width(&mut self, prefix: &str, side_db: f64) {
        let side = from_db(side_db);
        self.crossed(prefix, f64::midpoint(1.0, side), (1.0 - side) / 2.0);
    }

    pub(in super::super) fn same_sound(&mut self) {
        self.crossed("same", HALF, HALF);
    }

    fn crossed(&mut self, prefix: &str, own: f64, other: f64) {
        if self.channels != Channels::Stereo {
            return;
        }
        let taps = mem::take(&mut self.taps);
        let mut outs = Vec::new();
        for (index, suffix) in self.channels.suffixes().iter().enumerate() {
            let gains = if index == 0 {
                [own, other]
            } else {
                [other, own]
            };
            let node = self.add(
                format!("{prefix}_{suffix}"),
                Source::Builtin("mixer"),
                vec![("Gain 1", gains[0]), ("Gain 2", gains[1])],
            );
            self.link(taps[0].clone(), Port::of(&node, "In 1"));
            self.link(taps[1].clone(), Port::of(&node, "In 2"));
            outs.push(Port::of(&node, "Out"));
        }
        self.taps = outs;
    }
}
