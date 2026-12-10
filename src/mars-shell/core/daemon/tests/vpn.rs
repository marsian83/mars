#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::time::Duration;
use std::time::{SystemTime, UNIX_EPOCH};

use common::{Core, LONG_WAIT, eventually, snap};
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use serde_json::{Value, json};

const TUNNEL: &str = "se-sto-wg-001";
const ACTING_VERBS: [&str; 11] = [
    "vpn.up",
    "vpn.down",
    "vpn.toggle",
    "vpn.pick",
    "vpn.killswitch",
    "vpn.auto",
    "vpn.lan",
    "vpn.trust",
    "vpn.untrust",
    "vpn.import",
    "vpn.remove",
];

struct Tree {
    root: PathBuf,
}

impl Tree {
    fn made_up() -> Tree {
        let root = env::temp_dir().join(format!("mars-core-vpn-{}", process::id()));
        fs::remove_dir_all(&root).ok();
        let tree = Tree { root };
        for dir in [
            "sys/class/net",
            "run",
            "usr/lib/mars/root",
            "home-state/mars",
        ] {
            fs::create_dir_all(tree.root.join(dir)).unwrap();
        }
        fs::write(tree.root.join("usr/lib/mars/root/vpn-helper"), "").unwrap();
        write_json(
            &tree.root.join("var/lib/mars-vpn/profiles.json"),
            &json!([
            {"name": TUNNEL, "provider": "Mullvad", "endpoints": ["198.51.100.1:51820"], "full": true},
            {"name": "home", "endpoints": ["203.0.113.9:51820"], "full": true}]),
        );
        write_json(
            &tree.user_state("vpn-places.json"),
            &json!({TUNNEL: ["SE", "Sweden", "Stockholm"]}),
        );
        tree.set_vpn_state(&json!({"last": TUNNEL}));
        tree
    }

    fn state_home(&self) -> PathBuf {
        self.root.join("home-state")
    }

    fn user_state(&self, name: &str) -> PathBuf {
        self.state_home().join("mars").join(name)
    }

    fn set_vpn_state(&self, state: &Value) {
        write_json(&self.user_state("vpn.json"), state);
    }

    fn set_wireguard_interface(&self, name: &str, rx_packets: i64) {
        let dir = self.root.join("sys/class/net").join(name);
        fs::create_dir_all(dir.join("statistics")).unwrap();
        fs::write(dir.join("uevent"), "DEVTYPE=wireguard\nINTERFACE=x\n").unwrap();
        for (counter, value) in [
            ("rx_bytes", rx_packets * 100),
            ("tx_bytes", 500),
            ("rx_packets", rx_packets),
            ("tx_packets", 4),
        ] {
            fs::write(dir.join("statistics").join(counter), format!("{value}\n")).unwrap();
        }
    }

    fn start_core(&self) -> Core {
        Core::start_with(
            &["--modules", "vpn", "--observe"],
            &[
                ("MARS_SYSROOT", self.root.to_str().unwrap()),
                ("XDG_STATE_HOME", self.state_home().to_str().unwrap()),
            ],
        )
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).ok();
    }
}

fn write_json(path: &Path, value: &Value) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, value.to_string()).unwrap();
    fs::rename(tmp, path).unwrap();
}

fn vpn(core: &Core) -> Value {
    snap(&core.socket(), "vpn")
}

fn starts_off_with_the_last_server(core: &Core) {
    eventually(Duration::from_secs(3), || vpn(core)["ready"] == true);
    let v = vpn(core);
    assert_eq!(
        (
            v["kind"].clone(),
            v["bar"]["class"].clone(),
            v["bar"]["tooltip"].clone()
        ),
        (json!("off"), json!("off"), json!("VPN off"))
    );
    assert_eq!(v["server"]["title"], "Stockholm, Sweden");
    assert_eq!(v["manage"], "2");
}

fn connects_then_is_on_once_data_comes_back(tree: &Tree, core: &Core) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs_f64();
    let meant_on = json!({"last": TUNNEL, "profile": TUNNEL, "up_since": now});
    tree.set_vpn_state(&meant_on);
    eventually(Duration::from_secs(3), || vpn(core)["kind"] == "wait");
    tree.set_wireguard_interface(TUNNEL, 0);
    let mut state_changed_again = meant_on;
    state_changed_again["changed"] = json!(now);
    tree.set_vpn_state(&state_changed_again);
    eventually(Duration::from_secs(3), || vpn(core)["kind"] == "connecting");
    assert_eq!(
        vpn(core)["bar"]["tooltip"],
        "Connecting to Stockholm, Sweden (Mullvad)…"
    );
    tree.set_wireguard_interface(TUNNEL, 7);
    eventually(LONG_WAIT, || vpn(core)["kind"] == "on");
    assert_eq!(vpn(core)["bar"]["glyph"], "\u{F099D}");
}

fn panel_ticks_and_has_sub_pages_while_shown(core: &Core, ui: &mut Client) {
    ui.call("ui.shown", json!({"surfaces": ["vpn"]}))
        .unwrap()
        .unwrap();
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "vpn.servers")
            .as_array()
            .is_some_and(|a| a.len() == 2)
    });
    let places = snap(&core.socket(), "vpn.places");
    assert_eq!(places[0]["id"], "Mullvad/SE");
    assert_eq!(
        (places[0]["here"].clone(), vpn(core)["here"].clone()),
        (json!(false), json!(format!("server/{TUNNEL}")))
    );
    let line = vpn(core)["line"].as_str().unwrap().to_string();
    assert!(line.starts_with("Connected · 0:0"), "{line}");
    eventually(Duration::from_secs(4), || vpn(core)["line"] != line);
    ui.call("ui.shown", json!({"surfaces": []}))
        .unwrap()
        .unwrap();
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "vpn.places") == json!([])
    });
}

fn sees_the_kill_switch_when_its_directory_appears(tree: &Tree, core: &Core) {
    fs::remove_dir_all(tree.root.join("sys/class/net").join(TUNNEL)).unwrap();
    fs::create_dir_all(tree.root.join("run/mars-vpn")).unwrap();
    fs::write(
        tree.root.join("run/mars-vpn/killswitch"),
        format!("{TUNNEL}\n"),
    )
    .unwrap();
    eventually(Duration::from_secs(3), || vpn(core)["kind"] == "blocked");
    assert_eq!(vpn(core)["bar"]["class"], "blocked");
}

fn answers_status_and_refuses_every_acting_verb(ui: &mut Client) {
    let status = ui.call("vpn.status", json!({})).unwrap().unwrap();
    assert_eq!(
        status,
        json!({"kind": "blocked", "text": "blocked: Stockholm, Sweden (Mullvad)"})
    );
    for verb in ACTING_VERBS {
        assert_eq!(
            ui.call(verb, json!({})).unwrap().unwrap_err().code,
            "denied",
            "{verb}"
        );
    }
}

#[test]
fn follows_the_files_and_acts_on_nothing() {
    let tree = Tree::made_up();
    let core = tree.start_core();
    starts_off_with_the_last_server(&core);
    connects_then_is_on_once_data_comes_back(&tree, &core);
    let mut ui = core.client(Role::Ui);
    panel_ticks_and_has_sub_pages_while_shown(&core, &mut ui);
    sees_the_kill_switch_when_its_directory_appears(&tree, &core);
    answers_status_and_refuses_every_acting_verb(&mut ui);
}
