use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::super::names::overlap;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Changes {
    pub removes: Vec<String>,
    pub renames: Vec<(String, String)>,
    pub adds: Vec<String>,
}

impl Changes {
    #[must_use]
    pub(crate) fn is_empty(&self) -> bool {
        self.removes.is_empty() && self.renames.is_empty() && self.adds.is_empty()
    }

    #[must_use]
    pub(crate) fn missed<'changes>(
        &'changes self,
        present: &HashSet<String>,
    ) -> Option<&'changes str> {
        let added = |inner: &str| self.adds.iter().any(|add| overlap(add, inner));
        let removed = self
            .removes
            .iter()
            .map(String::as_str)
            .filter(|&name| !added(name) && present.contains(name));
        let renamed = self.renames.iter().filter_map(|(from, to)| {
            if !added(from) && present.contains(from) {
                Some(from.as_str())
            } else if present.contains(to) {
                None
            } else {
                Some(to.as_str())
            }
        });
        removed.chain(renamed).next()
    }
}
