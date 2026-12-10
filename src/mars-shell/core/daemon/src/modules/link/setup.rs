use serde_json::{Value, json};
use zbus::zvariant::{DeserializeDict, Type};

#[derive(Debug, Clone, Default, PartialEq, Eq, DeserializeDict, Type)]
#[zvariant(
    signature = "a{sv}",
    rename_all = "camelCase",
    crate = "zbus::zvariant"
)]
pub struct SetupStatus {
    state: String,
    closed: String,
    detail: String,
    ssid: String,
    password: String,
    wifi_qr: String,
    phones: u32,
    sent: u64,
    total: u64,
    downloads: u32,
    closes_at: u64,
}

#[derive(Debug, Default)]
pub(super) struct Setup {
    status: SetupStatus,
    rows: Vec<String>,
}

impl SetupStatus {
    pub(super) fn is_off(&self) -> bool {
        self.state == "off"
    }
}

impl Setup {
    pub(super) fn update(&mut self, status: SetupStatus) -> Option<String> {
        let new_network = status.wifi_qr != self.status.wifi_qr;
        self.status = status;
        if !new_network {
            return None;
        }
        self.rows.clear();
        Some(self.status.wifi_qr.clone()).filter(|text| !text.is_empty())
    }

    pub(super) fn qr_made(&mut self, text: &str, rows: Vec<String>) {
        if self.status.wifi_qr == text {
            self.rows = rows;
        }
    }

    pub(super) fn json(&self) -> Value {
        let status = &self.status;
        json!({
            "state": status.state,
            "closed": status.closed,
            "detail": status.detail,
            "ssid": status.ssid,
            "password": status.password,
            "rows": self.rows,
            "phones": status.phones,
            "sent": status.sent,
            "total": status.total,
            "downloads": status.downloads,
            "closes_at": status.closes_at,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(wifi_qr: &str) -> SetupStatus {
        SetupStatus {
            state: "on".into(),
            ssid: "mars-link setup 1ac32".into(),
            wifi_qr: wifi_qr.into(),
            ..SetupStatus::default()
        }
    }

    #[test]
    fn the_qr_code_is_made_again_only_for_a_new_network() {
        let mut setup = Setup::default();
        assert_eq!(setup.update(on("WIFI:a")), Some("WIFI:a".into()));
        setup.qr_made("WIFI:a", vec!["#".into()]);
        assert_eq!(setup.json()["rows"], json!(["#"]));

        let progress = SetupStatus {
            sent: 10,
            ..on("WIFI:a")
        };
        assert_eq!(setup.update(progress), None);
        assert_eq!(setup.json()["rows"], json!(["#"]));
        assert_eq!(setup.json()["sent"], 10);

        assert_eq!(setup.update(on("WIFI:b")), Some("WIFI:b".into()));
        setup.qr_made("WIFI:a", vec!["late".into()]);
        assert_eq!(setup.json()["rows"], json!([]));
        assert_eq!(setup.update(SetupStatus::default()), None);
    }
}
