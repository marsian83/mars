#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::collections::VecDeque;
use std::env;
use std::fs::{self, Permissions};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use common::{Core, calls, eventually, logging_script, snap};
use mars_core_proto::Role;
use mars_core_proto::client::{CallError, Client};
use serde_json::{Value, json};

const STOCKHOLM_1: &str = "se-sto-wg-001";
const STOCKHOLM_2: &str = "se-sto-wg-002";
const NO_ACCESS: &str = "No permission: run setup.sh, which installs mars-vpn's polkit rule.";
const LIST_KILLSWITCHES: &str =
    "systemctl list-units --plain --no-legend --state=active mars-vpn-killswitch@*.service";
const WG_SAYS: &str = "RTNETLINK answers: Operation not supported";
const CLOUDFLARE_SIGN_UP: &str = "https://api.cloudflareclient.com/v0a5641/reg";
const WARP_ENDPOINT: &str = "engage.cloudflareclient.com:2408";

struct World {
    root: PathBuf,
}

impl World {
    fn made_up(name: &str) -> World {
        let root = env::temp_dir().join(format!("mars-core-vpn-act-{}-{name}", process::id()));
        fs::remove_dir_all(&root).ok();
        let world = World { root };
        for dir in [
            "sys/class/net",
            "run",
            "usr/lib/mars/root",
            "state/mars",
            "bin",
            "runtime/mars-vpn",
        ] {
            fs::create_dir_all(world.root.join(dir)).unwrap();
        }
        fs::write(world.root.join("usr/lib/mars/root/vpn-helper"), "").unwrap();
        fs::write(
            world.root.join("var-index"),
            json!([
                {"name": STOCKHOLM_1, "provider": "Mullvad", "endpoints": ["198.51.100.1:51820"], "full": true},
                {"name": STOCKHOLM_2, "provider": "Mullvad", "endpoints": ["198.51.100.2:51820"], "full": true},
                {"name": "home", "endpoints": ["203.0.113.9:51820"], "full": true},
                {"name": "broken", "endpoints": ["203.0.113.10:51820"], "full": true}])
            .to_string(),
        )
        .unwrap();
        fs::create_dir_all(world.root.join("var/lib/mars-vpn")).unwrap();
        fs::rename(
            world.root.join("var-index"),
            world.root.join("var/lib/mars-vpn/profiles.json"),
        )
        .unwrap();
        fs::write(
            world.state("vpn-places.json"),
            json!({STOCKHOLM_1: ["SE", "Sweden", "Stockholm"], STOCKHOLM_2: ["SE", "Sweden", "Stockholm"]})
                .to_string(),
        )
        .unwrap();
        fs::write(
            world.state("vpn.json"),
            json!({"last": STOCKHOLM_1}).to_string(),
        )
        .unwrap();
        world.write_fakes();
        world
    }

    fn state(&self, name: &str) -> PathBuf {
        self.root.join("state/mars").join(name)
    }

    fn bin(&self) -> PathBuf {
        self.root.join("bin")
    }

    fn vpn_json(&self) -> Value {
        serde_json::from_str(&fs::read_to_string(self.state("vpn.json")).unwrap()).unwrap()
    }

    fn interface_up(&self, name: &str) -> bool {
        self.root.join("sys/class/net").join(name).exists()
    }

    fn write_fakes(&self) {
        let net = self.root.join("sys/class/net");
        let bin = self.bin();
        let active = bin.join("killswitches");
        let deny = bin.join("deny");
        logging_script(
            &bin,
            "systemctl",
            &format!(
                r#"NET={net}; ACTIVE={active}
[ "$1" = "--no-ask-password" ] && shift
verb=$1; shift
if [ "$verb" = list-units ]; then cat "$ACTIVE" 2>/dev/null; exit 0; fi
for unit in "$@"; do
  name=${{unit#*@}}; name=${{name%.service}}
  case "$verb $unit" in
    "start wg-quick@broken.service")
      echo "Job for $unit failed because the control process exited with error code." >&2; exit 1;;
    "start wg-quick@"*)
      while [ -e {hold} ]; do sleep 0.02; done
      mkdir -p "$NET/$name/statistics"; echo DEVTYPE=wireguard > "$NET/$name/uevent"
      for c in rx_bytes tx_bytes rx_packets tx_packets; do echo 0 > "$NET/$name/statistics/$c"; done;;
    "stop wg-quick@"*) rm -rf "$NET/$name";;
    "reload-or-restart mars-vpn-killswitch@"*)
      if [ -e {deny} ]; then echo "Failed to reload-or-restart $unit: Access denied" >&2; exit 4; fi
      grep -qx "$unit" "$ACTIVE" 2>/dev/null || echo "$unit" >> "$ACTIVE";;
    "stop mars-vpn-killswitch@"*) grep -vx "$unit" "$ACTIVE" > "$ACTIVE.new"; mv "$ACTIVE.new" "$ACTIVE";;
    *" mars-vpn-lan.service")
      if [ -e {deny} ]; then echo "Failed to $verb $unit: Access denied" >&2; exit 4; fi
      mkdir -p {run}; if [ "$verb" = start ]; then touch {run}/lan; else rm -f {run}/lan; fi;;
  esac
done"#,
                net = net.display(),
                active = active.display(),
                deny = deny.display(),
                run = self.root.join("run/mars-vpn").display(),
                hold = bin.join("hold-starts").display()
            ),
        );
        logging_script(
            &bin,
            "journalctl",
            &format!(
                "echo '[#] ip link add broken type wireguard'; echo '{WG_SAYS}'; echo '[#] ip link delete dev broken'"
            ),
        );
        logging_script(
            &bin,
            "ping",
            r#"case "$*" in
  *198.51.100.2*) echo "rtt min/avg/max/mdev = 4.1/5.000/5.9/0.4 ms";;
  *) echo "rtt min/avg/max/mdev = 39.0/40.000/41.0/0.4 ms";;
esac"#,
        );
        self.write_adding_fakes(&bin);
    }

    fn write_adding_fakes(&self, bin: &Path) {
        logging_script(
            bin,
            "pkexec",
            &format!(
                "cat > {dir}/pkexec-stdin
[ -f {dir}/pkexec-index ] && cp {dir}/pkexec-index {index}
cat {dir}/pkexec-says >&2; exit $(cat {dir}/pkexec-exit)",
                dir = bin.display(),
                index = self.root.join("var/lib/mars-vpn/profiles.json").display()
            ),
        );
        let signed_up = json!({
            "id": "00000000-0000-0000-0000-000000000000",
            "config": {
                "peers": [{"public_key": "bmXOC+F1FxEMF9dyiK2H5/1SUtzH0JuVo51h2wPfgyo=",
                           "endpoint": {"host": WARP_ENDPOINT, "v4": "162.159.192.1:0",
                                        "v6": "[2606:4700:d0::a29f:c001]:0"}}],
                "interface": {"addresses": {"v4": "172.16.0.2", "v6": "2606:4700:110:8a36::2"}}
            },
            "token": "made-up-token"
        });
        logging_script(
            bin,
            "curl",
            &format!(
                r#"case "$*" in
  *{CLOUDFLARE_SIGN_UP}*)
    cat > {posted}
    if [ -e {refuses} ]; then printf '{{"success":false}}429'; exit 0; fi
    printf '%s200' '{signed_up}';;
  *) exit 22;;
esac"#,
                refuses = bin.join("cloudflare-refuses").display(),
                posted = bin.join("curl-stdin").display()
            ),
        );
    }

    fn start_core(&self) -> Core {
        self.start_core_with(&["--modules", "vpn"])
    }

    fn start_core_with(&self, args: &[&str]) -> Core {
        Core::start_with(
            args,
            &[
                ("MARS_SYSROOT", self.root.to_str().unwrap()),
                ("XDG_STATE_HOME", self.root.join("state").to_str().unwrap()),
                (
                    "XDG_RUNTIME_DIR",
                    self.root.join("runtime").to_str().unwrap(),
                ),
                ("PATH", &format!("{}:/usr/bin", self.bin().display())),
            ],
        )
    }

    fn calls_since(&self, before: usize) -> Vec<String> {
        calls(&self.bin()).split_off(before)
    }
}

impl Drop for World {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).ok();
    }
}

fn act(c: &mut Client, verb: &str, args: Value) -> Result<Value, CallError> {
    c.call(verb, args).unwrap()
}

fn failure(c: &mut Client, verb: &str, args: Value) -> (String, String) {
    let e = act(c, verb, args).unwrap_err();
    (e.code, e.msg)
}

fn wg(verb: &str, name: &str) -> String {
    format!("systemctl --no-ask-password {verb} wg-quick@{name}.service")
}

fn killswitch(verb: &str, name: &str) -> String {
    format!("systemctl --no-ask-password {verb} mars-vpn-killswitch@{name}.service")
}

fn lan(verb: &str) -> String {
    format!("systemctl --no-ask-password {verb} mars-vpn-lan.service")
}

fn switching_on_goes_to_the_last_server(world: &World, core: &Core, c: &mut Client) {
    let before = calls(&world.bin()).len();
    assert_eq!(act(c, "vpn.up", json!({})), Ok(json!({})));
    assert_eq!(
        world.calls_since(before),
        [wg("start", STOCKHOLM_1), LIST_KILLSWITCHES.to_string()]
    );
    let state = world.vpn_json();
    assert_eq!(
        (&state["profile"], &state["last"], &state["location"]),
        (
            &json!(STOCKHOLM_1),
            &json!(STOCKHOLM_1),
            &json!(format!("server/{STOCKHOLM_1}"))
        )
    );
    assert!(
        state["up_since"].is_f64() && state["changed"].is_f64(),
        "{state}"
    );
    assert!(world.interface_up(STOCKHOLM_1));
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "vpn")["kind"] == "connecting"
    });
    assert_eq!(snap(&core.socket(), "vpn")["busy"], Value::Null);
}

fn the_kill_switch_follows_the_tunnel(world: &World, c: &mut Client) {
    let before = calls(&world.bin()).len();
    assert_eq!(act(c, "vpn.killswitch", json!({"on": true})), Ok(json!({})));
    assert_eq!(
        world.calls_since(before),
        [killswitch("reload-or-restart", STOCKHOLM_1)]
    );
    assert_eq!(world.vpn_json()["killswitch"], true);

    let before = calls(&world.bin()).len();
    act(c, "vpn.pick", json!({"place": "Mullvad/SE"})).unwrap();
    assert_eq!(
        world.calls_since(before),
        Vec::<String>::new(),
        "already there"
    );
    assert_eq!(world.vpn_json()["location"], "Mullvad/SE");

    let before = calls(&world.bin()).len();
    act(c, "vpn.pick", json!({"place": "server/home"})).unwrap();
    assert_eq!(
        world.calls_since(before),
        [
            killswitch("reload-or-restart", "home"),
            wg("stop", STOCKHOLM_1),
            wg("start", "home"),
            killswitch("reload-or-restart", "home"),
            LIST_KILLSWITCHES.to_string(),
            killswitch("stop", STOCKHOLM_1),
        ]
    );
    assert!(world.interface_up("home") && !world.interface_up(STOCKHOLM_1));
}

fn a_place_goes_to_its_fastest_server(world: &World, c: &mut Client) {
    let before = calls(&world.bin()).len();
    act(c, "vpn.pick", json!({"place": "Mullvad/SE"})).unwrap();
    let mut seen = world.calls_since(before);
    let mut pings: Vec<String> = seen.drain(..2).collect();
    pings.sort();
    assert_eq!(
        pings,
        [
            "ping -c 1 -W 1 -n -q 198.51.100.1",
            "ping -c 1 -W 1 -n -q 198.51.100.2"
        ]
    );
    assert_eq!(
        seen,
        [
            killswitch("reload-or-restart", STOCKHOLM_2),
            wg("stop", "home"),
            wg("start", STOCKHOLM_2),
            killswitch("reload-or-restart", STOCKHOLM_2),
            LIST_KILLSWITCHES.to_string(),
            killswitch("stop", "home"),
        ]
    );
    assert_eq!(world.vpn_json()["profile"], STOCKHOLM_2);
}

fn switching_off_lowers_everything(world: &World, c: &mut Client) {
    let before = calls(&world.bin()).len();
    assert_eq!(act(c, "vpn.down", json!({})), Ok(json!({})));
    assert_eq!(
        world.calls_since(before),
        [
            LIST_KILLSWITCHES.to_string(),
            killswitch("stop", STOCKHOLM_2),
            wg("stop", STOCKHOLM_2),
        ]
    );
    let state = world.vpn_json();
    assert!(
        state.get("profile").is_none() && state.get("up_since").is_none(),
        "{state}"
    );
    assert_eq!(state["killswitch"], true, "the switch stays armed");
    let before = calls(&world.bin()).len();
    act(c, "vpn.killswitch", json!({"on": false})).unwrap();
    assert_eq!(world.calls_since(before), [LIST_KILLSWITCHES]);
    assert!(world.vpn_json().get("killswitch").is_none());
}

fn a_failed_start_says_what_wg_quick_said(world: &World, core: &Core, c: &mut Client) {
    let before = calls(&world.bin()).len();
    assert_eq!(
        failure(c, "vpn.up", json!({"place": "broken"})),
        ("failed".to_string(), WG_SAYS.to_string())
    );
    let seen = world.calls_since(before);
    assert_eq!(seen[0], wg("start", "broken"));
    assert!(seen[1].starts_with("journalctl _SYSTEMD_UNIT=wg-quick@broken.service --since -2min"));
    assert_eq!(seen[2..], [LIST_KILLSWITCHES]);
    assert!(world.vpn_json().get("profile").is_none());
    assert_eq!(snap(&core.socket(), "vpn")["error"], WG_SAYS);
}

fn toggles_on_and_off(world: &World, c: &mut Client) {
    act(c, "vpn.toggle", json!({})).unwrap();
    assert_eq!(
        world.vpn_json()["profile"],
        STOCKHOLM_2,
        "to the place last picked"
    );
    act(c, "vpn.toggle", json!({})).unwrap();
    assert!(world.vpn_json().get("profile").is_none());
    assert!(!world.interface_up(STOCKHOLM_2));
}

fn a_refused_kill_switch_is_not_left_armed(world: &World, c: &mut Client) {
    act(c, "vpn.up", json!({"place": "home"})).unwrap();
    fs::write(world.bin().join("deny"), "").unwrap();
    assert_eq!(
        failure(c, "vpn.killswitch", json!({"on": true})),
        ("failed".to_string(), NO_ACCESS.to_string())
    );
    assert!(world.vpn_json().get("killswitch").is_none());
    fs::remove_file(world.bin().join("deny")).unwrap();
    act(c, "vpn.down", json!({})).unwrap();
}

fn trusts_networks_and_sets_auto(world: &World, c: &mut Client) {
    assert_eq!(
        failure(c, "vpn.trust", json!({})),
        (
            "failed".to_string(),
            "Not on Wi-Fi; name the network".to_string()
        )
    );
    act(c, "vpn.trust", json!({"ssid": "Cafe"})).unwrap();
    act(c, "vpn.trust", json!({"ssid": "Attic"})).unwrap();
    assert_eq!(world.vpn_json()["trusted"], json!(["Attic", "Cafe"]));
    act(c, "vpn.untrust", json!({"ssid": "Cafe"})).unwrap();
    assert_eq!(world.vpn_json()["trusted"], json!(["Attic"]));
    act(c, "vpn.untrust", json!({"ssid": "Attic"})).unwrap();
    assert!(world.vpn_json().get("trusted").is_none());
    act(c, "vpn.auto", json!({"on": false})).unwrap();
    assert_eq!(world.vpn_json()["auto"], false);
}

fn local_network_starts_and_stops_its_unit(world: &World, core: &Core, c: &mut Client) {
    let lan_shown = |on: bool| {
        eventually(Duration::from_secs(3), || {
            snap(&core.socket(), "vpn")["lan"] == on
        });
    };
    let before = calls(&world.bin()).len();
    act(c, "vpn.lan", json!({"on": false})).unwrap();
    assert_eq!(world.vpn_json()["lan"], false);
    lan_shown(false);
    act(c, "vpn.lan", json!({"on": true})).unwrap();
    assert_eq!(world.vpn_json()["lan"], true);
    lan_shown(true);
    let listed = LIST_KILLSWITCHES.to_string();
    assert_eq!(
        world.calls_since(before),
        [lan("stop"), listed.clone(), lan("start"), listed]
    );

    fs::write(world.bin().join("deny"), "").unwrap();
    assert_eq!(
        failure(c, "vpn.lan", json!({"on": false})),
        ("failed".to_string(), NO_ACCESS.to_string())
    );
    fs::remove_file(world.bin().join("deny")).unwrap();
    assert_eq!(
        world.vpn_json()["lan"],
        true,
        "a refused switch saves nothing"
    );
    lan_shown(true);
}

fn removing_goes_through_the_helper(world: &World, c: &mut Client) {
    let bin = world.bin();
    fs::write(bin.join("pkexec-exit"), "126").unwrap();
    fs::write(bin.join("pkexec-says"), "").unwrap();
    let before = calls(&bin).len();
    assert_eq!(
        failure(c, "vpn.remove", json!({"names": ["home"]})),
        ("cancelled".to_string(), "Cancelled".to_string())
    );
    let helper = world.root.join("usr/lib/mars/root/vpn-helper");
    assert_eq!(
        world.calls_since(before),
        [format!("pkexec {} remove home", helper.display())]
    );
    fs::write(bin.join("pkexec-exit"), "1").unwrap();
    fs::write(bin.join("pkexec-says"), "vpn-helper: home is in use\n").unwrap();
    assert_eq!(
        failure(c, "vpn.remove", json!({"names": ["home"]})),
        ("failed".to_string(), "home is in use".to_string())
    );
    fs::write(bin.join("pkexec-exit"), "0").unwrap();
    assert_eq!(
        act(c, "vpn.remove", json!({"names": ["home"]})),
        Ok(json!({}))
    );
}

fn importing_goes_through_the_helper(world: &World, c: &mut Client) {
    assert_eq!(
        failure(c, "vpn.import", json!({"paths": []})),
        ("failed".to_string(), "Nothing to add".to_string())
    );
    let files = world.root.join("files");
    fs::create_dir_all(files.join("zipped")).unwrap();
    let config = "[Interface]\nPrivateKey = x\n[Peer]\nEndpoint = 192.0.2.1:51820\n";
    fs::write(files.join("Mullvad nl-ams-wg-001.conf"), config).unwrap();
    fs::write(files.join("zipped/se-got-wg-002.conf"), config).unwrap();
    fs::write(files.join("zipped/readme.conf"), "not one").unwrap();
    let zipped = Command::new("bsdtar")
        .args(["-a", "-cf", "../servers.zip", "."])
        .current_dir(files.join("zipped"))
        .status()
        .unwrap();
    assert!(zipped.success());
    fs::write(files.join("notes.txt"), "").unwrap();
    let chosen: Vec<String> = ["Mullvad nl-ams-wg-001.conf", "servers.zip", "notes.txt"]
        .iter()
        .map(|name| files.join(name).display().to_string())
        .collect();
    let bin = world.bin();
    fs::write(bin.join("pkexec-exit"), "0").unwrap();
    let before = calls(&bin).len();
    let reply = act(c, "vpn.import", json!({"paths": chosen})).unwrap();
    assert_eq!(reply["added"], 2);
    assert_eq!(reply["message"], "Added 2 servers");
    assert_eq!(reply["skipped"], "Skipped 2 that weren't WireGuard configs");
    let helper = world.root.join("usr/lib/mars/root/vpn-helper");
    let seen = world.calls_since(before);
    assert_eq!(
        seen[0],
        format!(
            "pkexec {} import nl-ams-wg-001 se-got-wg-002",
            helper.display()
        )
    );
    assert_eq!(
        fs::read_to_string(bin.join("pkexec-stdin")).unwrap(),
        format!("{config}\0{config}"),
        "the configs go on stdin, not as paths"
    );
    assert!(seen[1].starts_with("curl "), "Mullvad's places: {seen:?}");
    let work = world.root.join("runtime/mars-vpn");
    assert_eq!(fs::read_dir(work).unwrap().count(), 0, "the keys are gone");
}

#[test]
fn panel_verbs_run_the_same_units_and_files_as_mars_vpn() {
    let world = World::made_up("panel");
    let core = world.start_core();
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "vpn")["ready"] == true
    });
    eventually(Duration::from_secs(3), || {
        calls(&world.bin()).contains(&lan("start"))
    });
    let mut c = core.client(Role::Ctl);
    switching_on_goes_to_the_last_server(&world, &core, &mut c);
    the_kill_switch_follows_the_tunnel(&world, &mut c);
    a_place_goes_to_its_fastest_server(&world, &mut c);
    switching_off_lowers_everything(&world, &mut c);
    a_failed_start_says_what_wg_quick_said(&world, &core, &mut c);
    toggles_on_and_off(&world, &mut c);
    a_refused_kill_switch_is_not_left_armed(&world, &mut c);
    trusts_networks_and_sets_auto(&world, &mut c);
    local_network_starts_and_stops_its_unit(&world, &core, &mut c);
    removing_goes_through_the_helper(&world, &mut c);
    importing_goes_through_the_helper(&world, &mut c);
}

#[test]
fn auto_connect_keeps_its_own_server_while_places_are_picked_by_hand() {
    let world = World::made_up("auto-place");
    let core = world.start_core();
    let mut c = core.client(Role::Ctl);
    act(&mut c, "vpn.auto_place", json!({"place": "home"})).unwrap();
    act(&mut c, "vpn.pick", json!({"place": "Mullvad/SE"})).unwrap();
    act(&mut c, "vpn.down", json!({})).unwrap();
    act(&mut c, "vpn.pick", json!({"place": "Mullvad/SE"})).unwrap();
    let state = world.vpn_json();
    assert_eq!(state["auto_place"], "server/home");
    assert_eq!(state["location"], "Mullvad/SE");
    assert_eq!(state["used"], json!({"Mullvad/SE": 2}));
    assert_eq!(
        failure(&mut c, "vpn.auto_place", json!({"place": "Mullvad/ZZ"})),
        (
            "failed".to_string(),
            "Nothing to connect to in ZZ".to_string()
        )
    );
    act(&mut c, "vpn.auto_place", json!({"place": "most-used"})).unwrap();
    assert!(world.vpn_json().get("auto_place").is_none());
    eventually(Duration::from_secs(3), || {
        let vpn = snap(&core.socket(), "vpn");
        vpn["auto_choice"] == "most-used" && vpn["auto_title"] == "Sweden"
    });
}

fn a_refused_sign_up_says_why_and_keeps_no_keys(world: &World, c: &mut Client) {
    let bin = world.bin();
    fs::write(bin.join("cloudflare-refuses"), "").unwrap();
    assert_eq!(
        failure(c, "vpn.pick", json!({"place": "offer/warp"})),
        (
            "failed".to_string(),
            "Cloudflare didn't sign this computer up: HTTP 429".to_string()
        )
    );
    fs::remove_file(bin.join("cloudflare-refuses")).unwrap();
    let work = world.root.join("runtime/mars-vpn");
    assert_eq!(fs::read_dir(work).unwrap().count(), 0, "no keys left");
}

fn the_helper_will_save_warp(world: &World) {
    let bin = world.bin();
    let index = world.root.join("var/lib/mars-vpn/profiles.json");
    let mut profiles: Value = serde_json::from_str(&fs::read_to_string(&index).unwrap()).unwrap();
    profiles
        .as_array_mut()
        .unwrap()
        .push(json!({"name": "warp", "provider": "Cloudflare",
        "endpoints": [WARP_ENDPOINT], "full": true}));
    fs::write(bin.join("pkexec-index"), profiles.to_string()).unwrap();
    fs::write(bin.join("pkexec-exit"), "0").unwrap();
    fs::write(bin.join("pkexec-says"), "").unwrap();
}

fn signs_up_then_saves_through_the_helper(world: &World, seen: &[String]) {
    assert!(
        seen[0].starts_with("curl ")
            && seen[0].contains("--data-binary @-")
            && seen[0].ends_with(CLOUDFLARE_SIGN_UP),
        "{seen:?}"
    );
    let posted = fs::read_to_string(world.bin().join("curl-stdin")).unwrap();
    let posted: Value = serde_json::from_str(&posted).unwrap();
    let public_key = posted["key"].as_str().unwrap();
    assert_eq!(posted["tunnel_type"], "wireguard", "{posted}");
    assert!(
        !seen[0].contains(public_key),
        "the body goes on stdin, not in curl's arguments"
    );
    let helper = world.root.join("usr/lib/mars/root/vpn-helper");
    assert_eq!(seen[1], format!("pkexec {} import warp", helper.display()));
    let sent = fs::read_to_string(world.bin().join("pkexec-stdin")).unwrap();
    let private_key = sent
        .lines()
        .find_map(|line| line.strip_prefix("PrivateKey = "))
        .unwrap();
    assert!(
        sent.starts_with("[Interface]\nPrivateKey = ")
            && sent.contains(&format!("Endpoint = {WARP_ENDPOINT}\n")),
        "{sent:?}"
    );
    assert!(
        !seen[0].contains(private_key) && !posted.to_string().contains(private_key),
        "the private key stays in core"
    );
    let work = world.root.join("runtime/mars-vpn");
    assert_eq!(fs::read_dir(work).unwrap().count(), 0, "no keys on disk");
}

#[test]
fn picking_warp_signs_up_once_then_connects() {
    let world = World::made_up("warp");
    let core = world.start_core();
    eventually(Duration::from_secs(3), || {
        calls(&world.bin()).contains(&lan("start"))
    });
    let mut c = core.client(Role::Ctl);
    a_refused_sign_up_says_why_and_keeps_no_keys(&world, &mut c);
    the_helper_will_save_warp(&world);
    let before = calls(&world.bin()).len();
    act(&mut c, "vpn.pick", json!({"place": "offer/warp"})).unwrap();
    signs_up_then_saves_through_the_helper(&world, &world.calls_since(before));
    assert!(world.interface_up("warp"));
    let again = calls(&world.bin()).len();
    act(&mut c, "vpn.down", json!({})).unwrap();
    act(&mut c, "vpn.pick", json!({"place": "server/warp"})).unwrap();
    assert!(
        !world
            .calls_since(again)
            .iter()
            .any(|call| call.starts_with("curl")),
        "signed up once"
    );
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "vpn")["warp"]["action"] == ""
    });
}

#[test]
fn switching_on_while_the_keeper_reconnects_starts_the_tunnel_once() {
    let world = World::made_up("keeper");
    fs::write(
        world.state("vpn.json"),
        json!({"profile": STOCKHOLM_1, "last": STOCKHOLM_1}).to_string(),
    )
    .unwrap();
    let hold = world.bin().join("hold-starts");
    fs::write(&hold, "").unwrap();
    let core = world.start_core();
    let starts = || {
        calls(&world.bin())
            .iter()
            .filter(|call| **call == wg("start", STOCKHOLM_1))
            .count()
    };
    eventually(Duration::from_secs(3), || starts() == 1);
    let mut c = core.client(Role::Ctl);
    let up = thread::spawn(move || act(&mut c, "vpn.up", json!({"place": STOCKHOLM_1})));
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "vpn")["busy"] == format!("server/{STOCKHOLM_1}")
    });
    fs::remove_file(&hold).unwrap();
    assert_eq!(up.join().unwrap(), Ok(json!({})));
    assert_eq!(starts(), 1, "{:?}", calls(&world.bin()));
    assert!(world.interface_up(STOCKHOLM_1));
}

#[test]
fn unreadable_state_is_kept_aside() {
    let world = World::made_up("aside");
    fs::write(world.state("vpn.json"), "{not json").unwrap();
    let core = world.start_core();
    let mut c = core.client(Role::Ctl);
    act(&mut c, "vpn.auto", json!({"on": true})).unwrap();
    assert_eq!(world.vpn_json(), json!({"auto": true}));
    let aside: Vec<String> = fs::read_dir(world.root.join("state/mars"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("vpn.json.unreadable-"))
        .collect();
    assert_eq!(aside.len(), 1, "{aside:?}");
    assert_eq!(
        fs::read_to_string(world.state(&aside[0])).unwrap(),
        "{not json"
    );
}

#[test]
fn state_that_can_not_be_opened_is_kept_aside_too() {
    let world = World::made_up("aside-closed");
    let settings = r#"{"killswitch": true, "trusted": ["Attic"]}"#;
    fs::write(world.state("vpn.json"), settings).unwrap();
    fs::set_permissions(world.state("vpn.json"), Permissions::from_mode(0o000)).unwrap();
    let core = world.start_core();
    let mut c = core.client(Role::Ctl);
    act(&mut c, "vpn.auto", json!({"on": true})).unwrap();
    assert_eq!(world.vpn_json(), json!({"auto": true}));
    let aside = fs::read_dir(world.root.join("state/mars"))
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.to_string_lossy().contains("vpn.json.unreadable-"))
        .expect("the file is still there");
    fs::set_permissions(&aside, Permissions::from_mode(0o600)).unwrap();
    assert_eq!(fs::read_to_string(&aside).unwrap(), settings);
}

#[derive(Default)]
struct FirewallHelper {
    decided: bool,
    wifi: Vec<String>,
    heard: Vec<String>,
    garbled: bool,
    lists_held: VecDeque<Option<Receiver<()>>>,
}

impl FirewallHelper {
    fn held(&mut self, request: &str) -> Option<Receiver<()>> {
        request
            .starts_with("trusted ")
            .then(|| self.lists_held.pop_front())??
    }

    fn answer(&mut self, request: &str) -> String {
        self.heard.push(request.to_string());
        if self.garbled {
            return "ok ?".into();
        }
        let (verb, args) = request.split_once(' ').unwrap();
        let args: Value = serde_json::from_str(args).unwrap();
        match verb {
            "trusted" => {
                return format!("ok {}", json!({"decided": self.decided, "wifi": self.wifi}));
            }
            "seed" => {
                self.decided = true;
                self.wifi = serde_json::from_value(args["wifi"].clone()).unwrap();
                self.wifi.push("Joined".into());
            }
            "trust-wifi" if args["name"] == "Unknown" => {
                return "Unknown isn't a saved Wi-Fi network.".into();
            }
            "trust-wifi" => self.wifi.push(args["name"].as_str().unwrap().into()),
            "untrust-wifi" => self.wifi.retain(|name| args["name"] != *name),
            _ => return "refused: not a firewall request".into(),
        }
        "ok".into()
    }
}

fn firewall_of(world: &World, helper: FirewallHelper) -> Arc<Mutex<FirewallHelper>> {
    fs::create_dir_all(world.root.join("run/mars")).unwrap();
    fs::create_dir_all(world.root.join("var/lib/mars")).unwrap();
    let listener = UnixListener::bind(world.root.join("run/mars/firewall.sock")).unwrap();
    let helper = Arc::new(Mutex::new(helper));
    let answering = Arc::clone(&helper);
    thread::spawn(move || {
        for caller in listener.incoming() {
            let mut caller = caller.unwrap();
            let mut request = String::new();
            BufReader::new(&caller).read_line(&mut request).unwrap();
            let mut helper = answering.lock().unwrap();
            let answer = helper.answer(request.trim_end());
            let held = helper.held(&request);
            drop(helper);
            thread::spawn(move || {
                if held.is_some_and(|held| held.recv().is_err()) {
                    return;
                }
                writeln!(caller, "{answer}").ok();
            });
        }
    });
    helper
}

#[test]
fn the_firewall_takes_over_the_trusted_networks_once_and_is_followed_from_then_on() {
    let world = World::made_up("firewall-seed");
    fs::write(
        world.state("vpn.json"),
        json!({"trusted": ["Attic"], "auto": false}).to_string(),
    )
    .unwrap();
    let helper = firewall_of(&world, FirewallHelper::default());
    let _core = world.start_core();
    let trusted_becomes = |names: &Value| {
        eventually(Duration::from_secs(5), || {
            world.vpn_json()["trusted"] == *names
        });
    };

    trusted_becomes(&json!(["Attic", "Joined"]));
    assert_eq!(
        helper.lock().unwrap().heard[1],
        r#"seed {"current":true,"wifi":["Attic"]}"#
    );

    helper.lock().unwrap().wifi = vec!["Office".into()];
    fs::write(world.root.join("var/lib/mars/firewall-choices.json"), "{}").unwrap();
    trusted_becomes(&json!(["Office"]));
}

#[test]
fn an_observing_core_leaves_the_firewall_and_its_own_copy_alone() {
    let world = World::made_up("firewall-observed");
    let helper = firewall_of(&world, FirewallHelper::default());
    let core = world.start_core_with(&["--modules", "vpn", "--observe"]);
    let shown = || snap(&core.socket(), "vpn")["trusted"].clone();
    eventually(Duration::from_secs(5), || shown() == json!([]));

    fs::write(world.root.join("var/lib/mars/firewall-choices.json"), "{}").unwrap();
    fs::write(
        world.state("vpn.json"),
        json!({"trusted": ["Attic"]}).to_string(),
    )
    .unwrap();
    eventually(Duration::from_secs(5), || shown() == json!(["Attic"]));

    assert_eq!(helper.lock().unwrap().heard, Vec::<String>::new());
    assert_eq!(world.vpn_json(), json!({"trusted": ["Attic"]}));
}

#[test]
fn a_vpn_that_connects_by_itself_keeps_the_joined_network_untrusted() {
    let world = World::made_up("firewall-auto");
    let helper = firewall_of(&world, FirewallHelper::default());
    let _core = world.start_core();

    eventually(Duration::from_secs(5), || {
        helper
            .lock()
            .unwrap()
            .heard
            .contains(&r#"seed {"current":false,"wifi":[]}"#.to_string())
    });
}

#[test]
fn trusting_goes_through_the_firewall_and_its_refusal_changes_nothing() {
    let world = World::made_up("firewall-trust");
    let helper = firewall_of(
        &world,
        FirewallHelper {
            decided: true,
            ..FirewallHelper::default()
        },
    );
    let core = world.start_core();
    let mut c = core.client(Role::Ctl);

    act(&mut c, "vpn.trust", json!({"ssid": "Cafe"})).unwrap();
    assert_eq!(helper.lock().unwrap().wifi, ["Cafe"]);
    assert_eq!(world.vpn_json()["trusted"], json!(["Cafe"]));

    assert_eq!(
        failure(&mut c, "vpn.trust", json!({"ssid": "Unknown"})),
        (
            "failed".to_string(),
            "Unknown isn't a saved Wi-Fi network.".to_string()
        )
    );
    assert_eq!(world.vpn_json()["trusted"], json!(["Cafe"]));

    act(&mut c, "vpn.untrust", json!({"ssid": "Cafe"})).unwrap();
    assert!(helper.lock().unwrap().wifi.is_empty());
    assert!(world.vpn_json().get("trusted").is_none());
}

#[test]
fn a_list_read_before_a_network_was_trusted_doesnt_take_it_away_again() {
    let world = World::made_up("firewall-late-list");
    let (let_go, held) = mpsc::channel();
    let helper = firewall_of(
        &world,
        FirewallHelper {
            decided: true,
            lists_held: [Some(held)].into(),
            ..FirewallHelper::default()
        },
    );
    let core = world.start_core();
    let mut c = core.client(Role::Ctl);
    eventually(Duration::from_secs(5), || {
        helper.lock().unwrap().heard.len() == 1
    });

    act(&mut c, "vpn.trust", json!({"ssid": "Cafe"})).unwrap();
    assert_eq!(world.vpn_json()["trusted"], json!(["Cafe"]));
    let_go.send(()).unwrap();

    let watched_until = Instant::now() + Duration::from_secs(1);
    while Instant::now() < watched_until {
        assert_eq!(world.vpn_json()["trusted"], json!(["Cafe"]));
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_firewall_that_stops_answering_holds_up_no_other_change() {
    let world = World::made_up("firewall-stuck");
    let (_never_let_go, held) = mpsc::channel();
    let helper = firewall_of(
        &world,
        FirewallHelper {
            decided: true,
            wifi: vec!["Office".into()],
            lists_held: [None, Some(held)].into(),
            ..FirewallHelper::default()
        },
    );
    let core = world.start_core();
    let mut c = core.client(Role::Ctl);
    eventually(Duration::from_secs(5), || {
        helper.lock().unwrap().heard.len() == 2
    });

    let asked = Instant::now();
    act(&mut c, "vpn.auto", json!({"on": true})).unwrap();
    assert!(asked.elapsed() < Duration::from_secs(10));
    eventually(Duration::from_secs(20), || {
        world.vpn_json()["trusted"] == json!(["Office"])
    });
}

#[test]
fn a_firewall_that_hangs_up_is_asked_again_and_a_change_there_waits_for_nothing() {
    let world = World::made_up("firewall-hangs-up");
    let hangs_up = || Some(mpsc::channel().1);
    let helper = firewall_of(
        &world,
        FirewallHelper {
            decided: true,
            wifi: vec!["Office".into()],
            lists_held: [hangs_up(), hangs_up()].into(),
            ..FirewallHelper::default()
        },
    );
    let _core = world.start_core();
    eventually(Duration::from_secs(20), || {
        helper.lock().unwrap().heard.len() == 2
    });
    fs::write(world.root.join("var/lib/mars/firewall-choices.json"), "{}").unwrap();
    eventually(Duration::from_secs(5), || {
        world.vpn_json()["trusted"] == json!(["Office"])
    });
}

#[test]
fn a_network_isnt_trusted_here_alone_when_the_firewall_cant_say_what_it_holds() {
    let world = World::made_up("firewall-garbled");
    let helper = firewall_of(
        &world,
        FirewallHelper {
            garbled: true,
            ..FirewallHelper::default()
        },
    );
    let core = world.start_core();
    let mut c = core.client(Role::Ctl);

    failure(&mut c, "vpn.trust", json!({"ssid": "Cafe"}));
    assert!(world.vpn_json().get("trusted").is_none());
    assert!(helper.lock().unwrap().wifi.is_empty());
}
