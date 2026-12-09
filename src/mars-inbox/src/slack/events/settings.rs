use std::sync::Arc;

use log::warn;
use serde_json::Value;

use crate::lock::lock;
use crate::slack::{Sl, sync};

use super::field;

pub(super) fn on_emoji_changed(sl: &Arc<Sl>) {
    let sl = Arc::clone(sl);
    tokio::spawn(async move {
        if let Err(e) = sync::emoji(&sl).await {
            warn!("the workspace's emoji: {e:#}");
        }
    });
}

pub(super) async fn on_pref_change(sl: &Sl, event: &Value) {
    let name = field(event, "name");
    if !matches!(name, "all_notifications_prefs" | "muted_channels") {
        return;
    }
    let value = event
        .get("value")
        .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string))
        .unwrap_or_default();
    sl.set_prefs(name, &value);
    sync::apply_prefs(sl);
    if let Some(bus) = sl.bus.get() {
        bus.history("").await;
    }
}

pub(super) fn on_own_group_changed(sl: &Sl, event: &Value, added: bool) {
    let group = field(event, "subteam_id");
    let mut groups = lock(&sl.my_groups);
    if added {
        groups.insert(group.to_string());
    } else {
        groups.remove(group);
    }
}
