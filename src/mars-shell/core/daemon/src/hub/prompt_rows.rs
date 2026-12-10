use serde_json::Value;

use super::hub_handle::Hub;

impl Hub {
    #[must_use]
    pub fn prompt_add(&self, owner: &str, kind: &str, fields: &Value) -> String {
        let (id, rows) = self.lock().prompts.add(owner, kind, fields);
        self.set_list("prompts", rows);
        id
    }

    pub fn prompt_update(&self, id: &str, change: &Value) {
        let rows = self.lock().prompts.update(id, change);
        if let Some(rows) = rows {
            self.set_list("prompts", rows);
        }
    }

    pub fn prompt_remove(&self, id: &str) {
        let rows = self.lock().prompts.remove(id);
        if let Some(rows) = rows {
            self.set_list("prompts", rows);
        }
    }

    pub fn prompts_drop_owned_by(&self, owner: &str) {
        let rows = self.lock().prompts.remove_owned_by(owner);
        if let Some(rows) = rows {
            self.set_list("prompts", rows);
        }
    }

    #[must_use]
    pub fn prompt_owner(&self, id: &str) -> Option<String> {
        self.lock().prompts.owner(id)
    }
}
