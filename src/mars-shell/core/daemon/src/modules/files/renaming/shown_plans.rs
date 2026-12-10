use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::planned::{PlannedRename, Refusal};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Revision(pub u64);

#[derive(Clone, Debug)]
pub(crate) struct ShownPlan {
    pub revision: Revision,
    pub chosen: Vec<PathBuf>,
    pub renames: Result<Vec<PlannedRename>, Refusal>,
}

#[derive(Default)]
struct Plans {
    last_revision: Revision,
    by_preview: HashMap<String, ShownPlan>,
}

#[derive(Clone, Default)]
pub struct ShownPlans(Arc<Mutex<Plans>>);

impl ShownPlans {
    #[must_use]
    pub(crate) fn next_revision(&self) -> Revision {
        let mut plans = self.lock();
        plans.last_revision = Revision(plans.last_revision.0 + 1);
        plans.last_revision
    }

    pub(crate) fn keep(&self, preview: &str, plan: ShownPlan) {
        let mut plans = self.lock();
        let newer_kept = plans
            .by_preview
            .get(preview)
            .is_some_and(|kept| kept.revision > plan.revision);
        if !newer_kept {
            plans.by_preview.insert(preview.to_owned(), plan);
        }
    }

    pub(crate) fn forget(&self, preview: &str) {
        self.lock().by_preview.remove(preview);
    }

    #[must_use]
    pub(crate) fn shown(&self, preview: &str, revision: Revision) -> Option<ShownPlan> {
        self.lock()
            .by_preview
            .get(preview)
            .filter(|plan| plan.revision == revision)
            .cloned()
    }

    fn lock(&self) -> MutexGuard<'_, Plans> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(revision: Revision) -> ShownPlan {
        ShownPlan {
            revision,
            chosen: Vec::new(),
            renames: Ok(Vec::new()),
        }
    }

    #[test]
    fn only_the_newest_revision_of_a_preview_is_kept() {
        let plans = ShownPlans::default();
        let (older, newer) = (plans.next_revision(), plans.next_revision());
        assert!(older < newer);
        plans.keep("sheet", plan(newer));
        plans.keep("sheet", plan(older));
        assert!(plans.shown("sheet", older).is_none());
        assert!(plans.shown("sheet", newer).is_some());
        assert!(plans.shown("other", newer).is_none());
        plans.forget("sheet");
        assert!(plans.shown("sheet", newer).is_none());
    }
}
