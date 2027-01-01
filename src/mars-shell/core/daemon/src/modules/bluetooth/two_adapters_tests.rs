use serde_json::{Value, json};

use super::view;
use crate::util::objmgr::Objects;

fn adapters_powered(first: bool, second: bool) -> Objects {
    let adapter = |powered: bool| json!({(view::ADAPTER): {"Powered": powered}});
    let objects: Value =
        json!({"/org/bluez/hci0": adapter(first), "/org/bluez/hci1": adapter(second)});
    serde_json::from_value(objects).expect("adapters read as objects")
}

#[test]
fn the_launcher_hears_of_the_adapter_the_panel_shows() {
    for (first, second, powered) in [
        (true, false, true),
        (false, true, true),
        (false, false, false),
    ] {
        let objs = adapters_powered(first, second);
        let panel = view::read(Some(&objs));
        assert_eq!(panel.state == "on", powered, "{first} {second}");
        assert_eq!(
            view::paired(Some(&objs))["powered"],
            powered,
            "{first} {second}"
        );
    }
}
