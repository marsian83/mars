use std::net::IpAddr;
use std::net::Ipv4Addr;
use std::net::SocketAddr;
use std::time::Duration;
use std::time::SystemTime;

use mars_link_proto::Dialing;
use mars_link_proto::Identity;
use mars_link_proto::KnownPeer;
use mars_link_proto::PairSecret;
use mars_link_proto::RecordReader;
use mars_link_proto::answer;

use super::*;
use crate::carrier::LinkKind;
use crate::carrier::Route;
use crate::connections::Dialed;
use crate::node::Node;
use crate::node::NodeConfig;

fn view(link: Option<LinkKind>) -> DeviceView {
    DeviceView {
        key: "key".to_owned(),
        name: "Tab".to_owned(),
        link,
        address: String::new(),
        presence: String::new(),
        direct_group: None,
    }
}

#[test]
fn the_app_still_reads_the_transport_as_via() {
    let direct = serde_json::to_value(view(Some(LinkKind::WifiDirect))).unwrap();
    assert_eq!(direct["via"], "network");
    assert!(direct.get("link").is_none());
    let cable = serde_json::to_value(view(Some(LinkKind::Cable))).unwrap();
    assert_eq!(cable["via"], "cable");
    assert!(serde_json::to_value(view(None)).unwrap()["via"].is_null());
}

#[test]
fn a_device_is_linked_whatever_the_kind() {
    assert!(view(Some(LinkKind::Wifi)).is_linked());
    assert!(!view(None).is_linked());
}

#[tokio::test]
async fn a_dial_that_succeeds_after_its_device_was_forgotten_is_over() {
    let state = std::env::temp_dir().join(format!("mars-link-forgotten-{}", std::process::id()));
    std::fs::remove_dir_all(&state).ok();
    let (node, _, _) = Node::start(NodeConfig {
        state_dir: state.clone(),
        name: "laptop".to_owned(),
        direct_group: None,
        longest_between_rounds: Duration::from_secs(30),
    })
    .unwrap();
    let mut hub = node.into_hub();
    let device = Identity::generate();
    let secret = PairSecret::from_bytes([7; 32]);
    let (dialing, initiation) =
        Dialing::start(&hub.identity, &device.public(), &secret, SystemTime::now());
    let known = [KnownPeer {
        key: hub.identity.public(),
        secret: &secret,
        last_accepted: None,
    }];
    let answered = answer(&device, &known, &initiation).unwrap();

    hub.dialing.insert(device.public());
    hub.on_dialed(Dialed {
        peer: device.public(),
        route: Route::Network {
            peer: SocketAddr::from((Ipv4Addr::LOCALHOST, 41_000)),
            local: IpAddr::V4(Ipv4Addr::LOCALHOST),
        },
        carrier: Box::new(tokio::io::duplex(64).0),
        records: RecordReader::default(),
        session: dialing.finish(&answered.reply).unwrap(),
        reply: None,
    });
    assert!(!hub.dialing.contains(&device.public()));
    assert!(hub.links.is_empty());
    std::fs::remove_dir_all(&state).ok();
}
