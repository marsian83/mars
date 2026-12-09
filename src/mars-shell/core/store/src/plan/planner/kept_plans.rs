use std::collections::VecDeque;

use serde_json::Value;

const KEPT_PLANS: usize = 8;

#[derive(Default)]
pub(crate) struct KeptPlans {
    plans: VecDeque<Value>,
}

impl KeptPlans {
    pub(crate) fn keep(&mut self, plan: Value) {
        if self.plans.len() == KEPT_PLANS {
            self.plans.pop_front();
        }
        self.plans.push_back(plan);
    }

    #[must_use]
    pub(crate) fn plan(&self, id: &str) -> Option<&Value> {
        self.plans.iter().find(|plan| plan["id"] == id)
    }
}
