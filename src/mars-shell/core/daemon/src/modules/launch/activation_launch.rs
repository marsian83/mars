use serde_json::json;

use super::commands::{FAILED, Failed, MODULE, STARTED, Started, asked_of};
use crate::hub::Hub;
use crate::util;
use crate::util::app_scope::Intent;
use crate::util::icon_rect::IconRect;

pub struct ActivationLaunch {
    hub: Hub,
    token: String,
}

impl ActivationLaunch {
    #[must_use]
    pub fn told(
        hub: &Hub,
        desktop_id: &str,
        intent: Option<Intent>,
        from: Option<IconRect>,
        place: Option<String>,
    ) -> Option<ActivationLaunch> {
        let started = Started {
            token: util::random_hex(),
            desktop_id: desktop_id.to_string(),
            pid: None,
            unit: None,
            asked: asked_of(intent)?,
            at_ms: util::now_ms(),
            from,
            place,
        };
        hub.tell(MODULE, STARTED, json!(started));
        Some(ActivationLaunch {
            hub: hub.clone(),
            token: started.token,
        })
    }

    pub fn failed(self) {
        let failed = Failed { token: self.token };
        self.hub.tell(MODULE, FAILED, json!(failed));
    }
}
