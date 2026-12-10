use futures_util::{FutureExt, StreamExt};
use serde::Deserialize;
use thiserror::Error;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use zbus::message::Type as MessageType;
use zbus::{Connection, MatchRule, MessageStream};

use super::Watcher;
use crate::module::Ctx;
use crate::util::jobs::StopOnDrop;
use crate::util::objmgr::{self, PROPERTIES};

const NETWORKD: &str = "org.freedesktop.network1";
const NETWORKD_PATH: &str = "/org/freedesktop/network1";
const NETWORKD_MANAGER: &str = "org.freedesktop.network1.Manager";
const CHANGES_QUEUE: usize = 64;
const ETHERNET: &str = "ether";
const MAIN_ROUTING_TABLE: u32 = 254;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Uplink {
    #[default]
    Other,
    Cable,
}

#[derive(Debug, Error)]
enum DescribeError {
    #[error("{0}")]
    Bus(#[from] zbus::Error),
    #[error("its description: {0}")]
    Description(#[from] serde_json::Error),
}

#[derive(Deserialize)]
struct Description {
    #[serde(rename = "Interfaces", default)]
    links: Vec<Link>,
}

#[derive(Deserialize)]
struct Link {
    #[serde(rename = "Type", default)]
    hardware: String,
    #[serde(rename = "Kind")]
    virtual_kind: Option<String>,
    #[serde(rename = "Routes", default)]
    routes: Vec<Route>,
}

#[derive(Deserialize)]
struct Route {
    #[serde(rename = "DestinationPrefixLength")]
    prefix_length: Option<u8>,
    #[serde(rename = "Table")]
    table: Option<u32>,
    #[serde(rename = "Priority", default)]
    metric: u32,
}

impl Route {
    fn is_default(&self) -> bool {
        self.prefix_length == Some(0) && self.table == Some(MAIN_ROUTING_TABLE)
    }
}

impl Link {
    fn is_cable(&self) -> bool {
        self.hardware == ETHERNET && self.virtual_kind.is_none()
    }

    fn default_route_metric(&self) -> Option<u32> {
        let defaults = self.routes.iter().filter(|route| route.is_default());
        defaults.map(|route| route.metric).min()
    }
}

impl Description {
    fn uplink(&self) -> Uplink {
        let carrying_traffic = self
            .links
            .iter()
            .filter_map(|link| Some((link.default_route_metric()?, link)))
            .min_by_key(|(metric, _)| *metric);
        match carrying_traffic {
            Some((_, link)) if link.is_cable() => Uplink::Cable,
            _ => Uplink::Other,
        }
    }
}

pub(super) struct UplinkWatch {
    pub news: UnboundedReceiver<Uplink>,
    _following: StopOnDrop,
}

impl UplinkWatch {
    pub(super) fn follow(ctx: &Ctx, connection: Connection) -> UplinkWatch {
        let (sender, news) = mpsc::unbounded_channel();
        let mut following = StopOnDrop::default();
        let task = ctx.spawn(async move {
            if let Err(error) = follow_changes(&connection, &sender).await {
                log::warn!("wifi: networkd's links: {error}");
            }
        });
        following.owns(task.abort_handle());
        UplinkWatch {
            news,
            _following: following,
        }
    }
}

impl Watcher {
    pub(super) async fn uplink_changed(&mut self, uplink: Uplink) {
        self.uplink = uplink;
        self.publish().await;
    }
}

async fn follow_changes(
    connection: &Connection,
    news: &UnboundedSender<Uplink>,
) -> zbus::Result<()> {
    let mut changes =
        MessageStream::for_match_rule(changes_rule()?, connection, Some(CHANGES_QUEUE)).await?;
    let mut told = None;
    loop {
        let uplink = uplink_now(connection).await;
        if told != Some(uplink) {
            told = Some(uplink);
            if news.send(uplink).is_err() {
                return Ok(());
            }
        }
        let Some(change) = changes.next().await else {
            return Err(zbus::Error::Failure(
                "the bus stopped sending networkd's changes".into(),
            ));
        };
        change?;
        while changes.next().now_or_never().flatten().is_some() {}
    }
}

fn changes_rule() -> zbus::Result<MatchRule<'static>> {
    Ok(MatchRule::builder()
        .msg_type(MessageType::Signal)
        .sender(NETWORKD)?
        .interface(PROPERTIES)?
        .member("PropertiesChanged")?
        .path_namespace(NETWORKD_PATH)?
        .build())
}

async fn uplink_now(connection: &Connection) -> Uplink {
    match describe(connection).await {
        Ok(description) => description.uplink(),
        Err(error) => {
            log::debug!("wifi: no networkd links: {error}");
            Uplink::Other
        }
    }
}

async fn describe(connection: &Connection) -> Result<Description, DescribeError> {
    let description: String = objmgr::get(
        connection,
        NETWORKD,
        NETWORKD_PATH,
        NETWORKD_MANAGER,
        "Describe",
    )
    .await?;
    Ok(serde_json::from_str(&description)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIFI_DEFAULT: &str = r#"{"DestinationPrefixLength": 0, "Table": 254, "Priority": 600}"#;
    const CABLE_DEFAULT: &str = r#"{"DestinationPrefixLength": 0, "Table": 254, "Priority": 100}"#;
    const LOCAL_SUBNET: &str = r#"{"DestinationPrefixLength": 24, "Table": 254, "Priority": 100}"#;
    const VPN_TABLE_DEFAULT: &str =
        r#"{"DestinationPrefixLength": 0, "Table": 51820, "Priority": 0}"#;

    fn uplink_of(links: &str) -> Uplink {
        let description: Description =
            serde_json::from_str(&format!(r#"{{"Interfaces": [{links}]}}"#)).unwrap();
        description.uplink()
    }

    fn link(name: &str, hardware: &str, routes: &[&str]) -> String {
        let routes = routes.join(",");
        format!(r#"{{"Name": "{name}", "Type": "{hardware}", "Routes": [{routes}]}}"#)
    }

    #[test]
    fn a_cable_with_the_default_route_is_the_uplink() {
        let links = link("enp1s0", "ether", &[CABLE_DEFAULT]);
        assert_eq!(uplink_of(&links), Uplink::Cable);
    }

    #[test]
    fn the_cheaper_default_route_wins_over_wifi() {
        let wifi = link("wlan0", "wlan", &[WIFI_DEFAULT]);
        let cable = link("enp1s0", "ether", &[CABLE_DEFAULT]);
        assert_eq!(uplink_of(&format!("{wifi},{cable}")), Uplink::Cable);
    }

    #[test]
    fn a_cable_without_a_gateway_leaves_wifi_the_uplink() {
        let wifi = link("wlan0", "wlan", &[WIFI_DEFAULT]);
        let cable = link("enp1s0", "ether", &[LOCAL_SUBNET]);
        assert_eq!(uplink_of(&format!("{wifi},{cable}")), Uplink::Other);
    }

    #[test]
    fn a_cable_still_asking_for_an_address_is_not_the_uplink() {
        assert_eq!(uplink_of(&link("enp1s0", "ether", &[])), Uplink::Other);
    }

    #[test]
    fn virtual_links_and_other_tables_are_not_cables() {
        let wifi = link("wlan0", "wlan", &[WIFI_DEFAULT]);
        let veth = r#"{"Name": "veth0", "Type": "ether", "Kind": "veth",
            "Routes": [{"DestinationPrefixLength": 0, "Table": 254, "Priority": 50}]}"#;
        let tunnel = link("wg0", "none", &[VPN_TABLE_DEFAULT]);
        assert_eq!(uplink_of(&format!("{wifi},{veth},{tunnel}")), Uplink::Other);
    }

    #[test]
    fn links_without_a_type_or_routes_still_parse() {
        assert_eq!(uplink_of(r#"{"Name": "lo"}"#), Uplink::Other);
        assert_eq!(uplink_of(""), Uplink::Other);
    }
}
