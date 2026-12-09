use super::*;
use crate::carrier::LinkKind;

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
