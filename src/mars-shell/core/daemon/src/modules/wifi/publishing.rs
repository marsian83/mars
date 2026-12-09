use serde_json::{Map, Value, json};
use tokio::task;

use super::watcher::Watcher;
use super::{hotspot, view};

impl Watcher {
    pub(super) async fn poll_hotspot(&mut self) {
        self.bound = hotspot::bound().await;
        if self.hotspot_on() {
            self.stations = task::spawn_blocking(hotspot::stations)
                .await
                .unwrap_or_default();
        } else {
            self.stations.clear();
        }
    }

    pub(super) fn hotspot_on(&self) -> bool {
        self.hotspot.shown.get("state").and_then(Value::as_str) == Some("on")
    }

    pub(super) async fn publish(&mut self) {
        let s = view::read(self.objs.as_ref(), &self.signals);
        let asked = self.hotspot_asked_power();
        let running = hotspot::running(&self.hotspot.shown, asked);
        let summary = match (running, self.hotspot_on()) {
            (false, _) => "Off".to_string(),
            (true, false) if asked.is_some() => "Starting…".to_string(),
            _ => view::hotspot_summary(&self.hotspot.shown, self.stations.len()),
        };
        let (mut main, mut rows) = view::main(&s, self.diag.as_ref(), &summary, &mut self.order);
        self.acting.overlay(&s, &mut main, &mut rows);
        if self.portal == Some(true) && main["current"].is_object() {
            main["portal"] = true.into();
        }
        self.ctx.state("wifi", main);
        self.ctx.list("wifi.networks", rows);
        self.ctx.list("wifi.saved", view::saved(&s));
        let info = if self.info_for == s.connected {
            self.info.clone()
        } else {
            Map::new()
        };
        self.ctx
            .state("wifi.link", view::link(&s, self.diag.as_ref(), &info));
        let on = self.hotspot_on();
        self.ctx.state(
            "wifi.bar",
            view::bar(
                self.objs.as_ref(),
                on,
                self.signal.bars_by_station(),
                self.uplink,
            ),
        );
        self.publish_hotspot(on, running, asked, summary).await;
    }

    pub(super) async fn publish_hotspot(
        &self,
        on: bool,
        running: bool,
        asked: Option<hotspot::Power>,
        summary: String,
    ) {
        let settings = hotspot::settings().await;
        let pending = if on {
            self.hotspot
                .shown
                .get("pending")
                .cloned()
                .unwrap_or(json!([]))
        } else {
            json!([])
        };
        let name = settings.as_ref().and_then(|s| s.get("name")).cloned();
        self.ctx.state(
            "wifi.hotspot",
            json!({"state": self.hotspot.shown.get("state"), "running": running,
                   "summary": summary, "name": name, "pending": pending, "clients": self.stations.len()}),
        );
        let shown = hotspot::Shown {
            state: &self.hotspot.shown,
            asked,
            settings: settings.as_ref(),
            stations: &self.stations,
            bound: &self.bound,
            summary,
            failed: self.hotspot.failed_since(self.hotspot_failures_from),
        };
        self.ctx.state("hotspot", hotspot::topic(&shown));
    }
}
