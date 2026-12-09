use std::collections::HashMap;

use zbus::zvariant::Value as Variant;

use super::super::Watcher;
use super::super::view::{ADAPTER, BLUEZ, Read};
use super::CALL_WITHIN;
use crate::util::bus_call::{self, Target};

impl Watcher {
    pub(crate) fn follow_discovery(&mut self, s: &Read) {
        if !self.ctx.opts.may_act(self.ctx.id) {
            return;
        }
        if s.state != "on" {
            self.acting.discovery = None;
            return;
        }
        if !self.shown || self.acting.discovery == s.adapter {
            return;
        }
        let Some(adapter) = s.adapter.clone() else {
            return;
        };
        self.acting.discovery = Some(adapter.clone());
        let conn = self.conn.clone();
        self.ctx.spawn(async move {
            let target = Target {
                service: BLUEZ,
                path: &adapter,
                interface: ADAPTER,
            };
            let filter = HashMap::from([("DuplicateData", Variant::from(false))]);
            if let Err(error) = bus_call::call(
                &conn,
                &target,
                "SetDiscoveryFilter",
                &(filter,),
                CALL_WITHIN,
            )
            .await
            {
                log::debug!("bluetooth: discovery filter: {error}");
            }
            match bus_call::call(&conn, &target, "StartDiscovery", &(), CALL_WITHIN).await {
                Err(error) if error.short_name() != "InProgress" => {
                    log::info!("bluetooth: discovery: {error}");
                }
                Ok(()) | Err(_) => {}
            }
        });
    }

    pub(crate) fn stop_discovery(&mut self) {
        let Some(adapter) = self.acting.discovery.take() else {
            return;
        };
        let conn = self.conn.clone();
        self.ctx.spawn(async move {
            let target = Target {
                service: BLUEZ,
                path: &adapter,
                interface: ADAPTER,
            };
            if let Err(error) =
                bus_call::call(&conn, &target, "StopDiscovery", &(), CALL_WITHIN).await
            {
                log::debug!("bluetooth: stop discovery: {error}");
            }
        });
    }
}
