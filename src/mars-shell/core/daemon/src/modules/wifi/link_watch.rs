use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use tokio::task;
use tokio::time::Instant;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

use super::host_addresses::addresses;
use super::watcher::Watcher;
use super::{portal, view};
use crate::modules::media::mpris::json_of;
use crate::util::objmgr;

const ADDRESSES_SETTLE: Duration = Duration::from_secs(20);
const SIGNAL_LEVEL_PER_DBM: f64 = 100.0;

impl Watcher {
    pub(super) async fn ask_signal_levels(&mut self, s: &view::Read) {
        let Some(dev) = &s.device else { return };
        if let Ok(list) = objmgr::get::<Vec<(OwnedObjectPath, i16)>>(
            &self.conn,
            view::IWD,
            dev,
            view::STATION,
            "GetOrderedNetworks",
        )
        .await
        {
            self.signals = list
                .into_iter()
                .map(|(p, level)| (p.to_string(), f64::from(level) / SIGNAL_LEVEL_PER_DBM))
                .collect();
        }
    }

    pub(super) async fn link(&mut self) {
        self.poll_hotspot().await;
        let s = view::read(self.objs.as_ref(), &self.signals);
        if !view::joined_states(&s.state) {
            self.diag = None;
            self.portal_for = None;
            self.portal = None;
            self.publish().await;
            return;
        }
        let Some(dev) = s.device.as_ref() else { return };
        let diagnostics = objmgr::get::<HashMap<String, OwnedValue>>(
            &self.conn,
            view::IWD,
            dev,
            view::DIAG,
            "GetDiagnostics",
        )
        .await;
        self.diag = diagnostics
            .ok()
            .map(|m| m.into_iter().map(|(k, v)| (k, json_of(&v))).collect());
        if self.info_for != s.connected || self.addresses_unsettled() {
            self.info_for.clone_from(&s.connected);
            let ifname = s.ifname;
            if let Ok(info) = task::spawn_blocking(move || addresses(&ifname)).await {
                self.info = info;
                self.info_read_at = Some(Instant::now());
            }
        }
        self.look_for_portal(s.connected.as_deref());
        self.publish().await;
    }

    pub(super) fn addresses_changed(&mut self) {
        self.info_settles_by = Some(Instant::now() + ADDRESSES_SETTLE);
    }

    pub(super) fn addresses_unsettled(&self) -> bool {
        self.info_settles_by
            .is_some_and(|settled| self.info_read_at.is_none_or(|read_at| read_at <= settled))
    }

    pub(super) fn look_for_portal(&mut self, network: Option<&str>) {
        let Some(network) = network else { return };
        let now = Instant::now();
        let fresh = self.portal_for.as_deref() == Some(network)
            && self
                .portal_at
                .is_some_and(|at| now.duration_since(at) < portal::RECHECK_AFTER);
        if fresh {
            return;
        }
        if self.portal_for.as_deref() != Some(network) {
            self.portal = None;
        }
        self.portal_for = Some(network.to_string());
        self.portal_at = Some(now);
        let http = Arc::clone(&self.http);
        let answers = self.portal_answers.clone();
        let network = network.to_string();
        task::spawn(async move {
            let captive = portal::check(http).await;
            answers.send((network, captive)).ok();
        });
    }

    pub(super) async fn portal_answered(&mut self, network: &str, captive: Option<bool>) {
        if self.portal_for.as_deref() == Some(network) {
            self.portal = captive;
            self.publish().await;
        }
    }
}
