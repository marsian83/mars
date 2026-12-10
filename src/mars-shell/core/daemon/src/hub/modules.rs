use std::sync::Arc;

use mars_core_proto::Kind;
use serde_json::json;

use super::hub_handle::Hub;
use super::inner::open_note;
use super::module_status::ModuleStatus;
use super::topic::snapshot;
use crate::mailbox::Mailbox;
use crate::module::Module;

impl Hub {
    pub fn declare_module(&self, module: &Arc<dyn Module>) {
        for (name, kind) in module.topics() {
            self.declare(&name, kind, module.id());
        }
        let mailbox = Mailbox::new(Arc::clone(module));
        let mut hub = self.lock();
        hub.mailboxes.insert(module.id().to_string(), mailbox);
        hub.modules.push(
            json!({"id": module.id(), "status": ModuleStatus::Starting.as_str(), "restarts": 0}),
        );
        let rows = hub.modules.clone();
        drop(hub);
        self.set_list("core.modules", rows);
    }

    pub fn module_status(
        &self,
        id: &str,
        status: ModuleStatus,
        restarts: u32,
        error: Option<&str>,
    ) {
        let rows = {
            let mut hub = self.lock();
            let Some(row) = hub.modules.iter_mut().find(|row| row["id"] == id) else {
                return;
            };
            *row =
                json!({"id": id, "status": status.as_str(), "restarts": restarts, "error": error});
            hub.modules.clone()
        };
        self.set_list("core.modules", rows);
    }

    pub fn mark_not_ready(&self, owner: &str) {
        let mut hub = self.lock();
        let hub = &mut *hub;
        for (name, entry) in hub
            .topics
            .iter_mut()
            .filter(|(_, entry)| entry.owner == owner)
        {
            if !matches!(entry.kind, Kind::State | Kind::List) || !entry.published {
                continue;
            }
            entry.published = false;
            entry.seq += 1;
            if let Some(snap) = snapshot(name, entry) {
                for id in &entry.subs {
                    if let Some(connection) = hub.clients.get(id) {
                        connection.out.push_snap(name, snap.clone());
                    }
                }
            }
        }
    }

    pub fn reopen(&self, owner: &str) {
        let hub = self.lock();
        let Some(mailbox) = hub.mailboxes.get(owner) else {
            return;
        };
        for (name, _) in hub
            .topics
            .iter()
            .filter(|(_, entry)| entry.dynamic && entry.owner == owner)
        {
            if let Some((_, args)) = mars_core_proto::topic::split(name) {
                mailbox.push_internal(open_note(name, &args));
            }
        }
    }
}
