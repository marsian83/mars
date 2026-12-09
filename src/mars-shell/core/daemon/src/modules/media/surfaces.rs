use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Surfaces {
    pub(super) panel: bool,
    pub(super) lock: bool,
}

impl Surfaces {
    pub(super) fn of(shown: &BTreeSet<String>) -> Surfaces {
        Surfaces {
            panel: shown.contains("media"),
            lock: shown.contains("lock"),
        }
    }
    pub(super) fn following(self) -> bool {
        self.panel || self.lock
    }
}
