#![expect(
    clippy::used_underscore_binding,
    reason = "zbus's interface macro passes on the arguments a fake ignores"
)]
#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::collections::HashMap;
use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use common::{Bus, BusKind, Core, GIVES_UP_AFTER, calls, eventually, logging_script, snap};
use mars_core_proto::Role;
use mars_core_proto::client::{CallError, Client};
use regex::Regex;
use serde_json::{Value, json};
use tokio::runtime::Runtime;
use zbus::Connection;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::OwnedValue;

const USER: &str = "tester";
const REASON_COMES_WITHIN: Duration = Duration::from_secs(3);
const PHONE: &str = "aa:bb:cc:00:00:01";
const TABLET: &str = "aa:bb:cc:00:00:02";
const START: &str = "systemctl start --no-block --no-ask-password mars-hotspot@tester.service";
const STOP: &str = "systemctl stop --no-block --no-ask-password mars-hotspot@tester.service";
const NOT_INSTALLED: &str = "The hotspot isn't installed yet: run setup (Super+Shift+R).";
const STATION_DUMP: &str = "Station aa:bb:cc:00:00:01 (on ap0)
\tinactive time:\t100 ms
\trx bytes:\t524288
\ttx bytes:\t1572864
\tsignal:  \t-52 [-52, -55] dBm
\tconnected time:\t300 seconds
Station aa:bb:cc:00:00:02 (on ap0)
\trx bytes:\t100
\ttx bytes:\t200
\tconnected time:\t20 seconds
";

struct World {
    root: PathBuf,
    session: Bus,
}

impl World {
    fn made_up(name: &str) -> World {
        let root = env::temp_dir().join(format!("mars-core-hotspot-{}-{name}", process::id()));
        fs::remove_dir_all(&root).ok();
        let world = World {
            root,
            session: Bus::start(BusKind::Session),
        };
        for dir in ["bin", "run", "config", "var/lib/mars-hotspot"] {
            fs::create_dir_all(world.root.join(dir)).unwrap();
        }
        fs::write(world.root.join("bin/iw-says"), STATION_DUMP).unwrap();
        fs::write(
            world.root.join("run/leases"),
            format!("1 {PHONE} 192.168.50.10 Pixel 01:aa\n1 {TABLET} 192.168.50.11 * *\n"),
        )
        .unwrap();
        world.write_fakes();
        world
    }

    fn write_fakes(&self) {
        let bin = self.root.join("bin");
        let state = self.state_file();
        let on = json!({"state": "on", "freq": 2437, "channel": 6, "mode": "n",
                        "pending": [{"mac": TABLET, "name": "Tab"}]});
        logging_script(
            &bin,
            "systemctl",
            &format!(
                r#"[ -e {bin}/missing ] && {{ echo "Failed to start $3: Unit $3 not found." >&2; exit 5; }}
case "$1" in
  start) if [ -e {bin}/refused ]; then
      printf '{{"state": "failed", "detail": "No Wi-Fi adapter", "user": "tester", "since": %s}}' "$(date +%s.%N)" > {state}
    elif [ ! -e {bin}/stuck ]; then echo '{on}' > {state}; fi;;
  stop) rm -f {state};;
esac"#,
                bin = bin.display(),
                state = state.display()
            ),
        );
        logging_script(&bin, "iw", &format!("cat {}/iw-says", bin.display()));
    }

    fn state_file(&self) -> PathBuf {
        self.root.join("run/state.json")
    }

    fn settings_file(&self) -> PathBuf {
        self.root.join("config/mars/hotspot.json")
    }

    fn settings(&self) -> Value {
        serde_json::from_str(&fs::read_to_string(self.settings_file()).unwrap()).unwrap()
    }

    fn bin_calls(&self) -> Vec<String> {
        calls(&self.root.join("bin"))
            .into_iter()
            .filter(|c| c.starts_with("systemctl"))
            .collect()
    }

    fn start_core(&self, bus: &Bus, extra: &[&str]) -> Core {
        let mut args = vec!["--modules", "wifi"];
        args.extend_from_slice(extra);
        Core::start_with(
            &args,
            &[
                ("DBUS_SYSTEM_BUS_ADDRESS", &bus.address),
                ("DBUS_SESSION_BUS_ADDRESS", &self.session.address),
                ("MARS_HOTSPOT_STATE", self.state_file().to_str().unwrap()),
                ("MARS_SYSROOT", self.root.to_str().unwrap()),
                (
                    "XDG_CONFIG_HOME",
                    self.root.join("config").to_str().unwrap(),
                ),
                ("LOGNAME", USER),
                ("USER", USER),
                (
                    "PATH",
                    &format!("{}:/usr/bin", self.root.join("bin").display()),
                ),
            ],
        )
    }
}

impl Drop for World {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).ok();
    }
}

fn hotspot(core: &Core) -> Value {
    snap(&core.socket(), "hotspot")
}

fn act(c: &mut Client, verb: &str, args: Value) -> Result<Value, CallError> {
    c.call(verb, args).unwrap()
}

fn failure(c: &mut Client, verb: &str, args: Value) -> (String, String) {
    let e = act(c, verb, args).unwrap_err();
    (e.code, e.msg)
}

fn is_password(text: &str) -> bool {
    Regex::new(r"^[a-hjkmnp-z2-9]{4}-[a-hjkmnp-z2-9]{4}-[a-hjkmnp-z2-9]{4}$")
        .unwrap()
        .is_match(text)
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs_f64()
}

fn turns_on_with_first_settings(world: &World, core: &Core, c: &mut Client) {
    eventually(Duration::from_secs(3), || hotspot(core)["running"] == false);
    assert!(hotspot(core).get("password").is_none(), "no settings yet");
    assert_eq!(act(c, "hotspot.power", json!({"on": true})), Ok(json!({})));
    assert_eq!(world.bin_calls(), [START]);
    let settings = world.settings();
    assert!(
        is_password(settings["password"].as_str().unwrap()),
        "{settings}"
    );
    assert_eq!(
        (&settings["vpn"], &settings["approve"], &settings["passes"]),
        (&json!(true), &json!(true), &json!([]))
    );
    let mode = fs::metadata(world.settings_file())
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
    eventually(GIVES_UP_AFTER, || {
        hotspot(core)["summary"] == "On · 1 waiting"
    });
    let h = hotspot(core);
    assert_eq!(
        (&h["state"], &h["subtitle"], &h["summary"]),
        (
            &json!("on"),
            &json!("2.4 GHz · Wi-Fi 4 · Channel 6"),
            &json!("On · 1 waiting")
        )
    );
    assert_eq!(h["password"], settings["password"]);
}

fn lists_who_waits_and_who_is_on(core: &Core, ui: &mut Client) {
    ui.call("ui.shown", json!({"surfaces": ["wifi", "wifi.hotspot"]}))
        .unwrap()
        .unwrap();
    eventually(Duration::from_secs(3), || {
        hotspot(core)["clients"]
            .as_array()
            .is_some_and(|c| c.len() == 1)
    });
    let h = hotspot(core);
    assert_eq!(h["pending"], json!([{"mac": TABLET, "name": "Tab"}]));
    let phone = &h["clients"][0];
    assert_eq!(
        (&phone["mac"], &phone["name"], &phone["pass"]),
        (&json!(PHONE), &json!("Pixel"), &json!(false))
    );
    assert_eq!(
        (&phone["down"], &phone["up"]),
        (&json!(1_572_864), &json!(524_288))
    );
    assert_eq!(
        phone["tooltip"],
        "192.168.50.10 · AA:BB:CC:00:00:01 · Connected 5 min · -52 dBm"
    );
}

fn lets_in_and_hands_out_passes(world: &World, core: &Core, c: &mut Client) {
    assert_eq!(
        act(c, "hotspot.allow", json!({"mac": TABLET})),
        Ok(json!({}))
    );
    assert_eq!(world.settings()["allowed"], json!([TABLET]));
    eventually(Duration::from_secs(3), || {
        hotspot(core)["pending"] == json!([])
    });
    let made = act(c, "hotspot.pass_new", json!({})).unwrap();
    let id = made["id"].as_str().unwrap().to_string();
    let passes = world.settings()["passes"].clone();
    assert_eq!(passes[0]["id"], id);
    assert!(is_password(passes[0]["password"].as_str().unwrap()));
    eventually(GIVES_UP_AFTER, || {
        hotspot(core)["passes"][0]["sub"] == "Expires in 24 h"
    });
    fs::write(
        world.root.join(format!("var/lib/mars-hotspot/{USER}.json")),
        json!({&id: {"mac": PHONE, "at": now() - 120.0, "name": "Pixel"}}).to_string(),
    )
    .unwrap();
    eventually(Duration::from_secs(4), || {
        hotspot(core)["passes"][0]["used"] == true
    });
    let h = hotspot(core);
    assert_eq!(
        h["clients"][1]["mac"], PHONE,
        "the tablet, let in, is newer"
    );
    assert_eq!(
        (
            &h["passes"][0]["device"],
            &h["passes"][0]["sub"],
            &h["clients"][1]["pass"]
        ),
        (&json!("Pixel"), &json!("Connected"), &json!(true))
    );
    act(c, "hotspot.block", json!({"mac": PHONE})).unwrap();
    let settings = world.settings();
    assert_eq!(
        (&settings["blocked"], &settings["passes"]),
        (&json!([PHONE]), &json!([])),
        "its pass goes with it"
    );
    act(c, "hotspot.unblock", json!({"mac": PHONE})).unwrap();
    assert_eq!(world.settings()["blocked"], json!([]));
    act(c, "hotspot.pass_new", json!({})).unwrap();
    let id = world.settings()["passes"][0]["id"].clone();
    act(c, "hotspot.pass_remove", json!({"id": id})).unwrap();
    assert_eq!(world.settings()["passes"], json!([]));
}

fn changes_settings_as_the_root_side_allows(world: &World, core: &Core, c: &mut Client) {
    assert_eq!(
        failure(c, "hotspot.set", json!({"password": "short"})),
        ("failed".into(), "Password: 8 to 63 characters".into())
    );
    assert_eq!(
        failure(c, "hotspot.set", json!({"password": " spaced-out "})),
        ("failed".into(), "Password: no space at either end".into())
    );
    assert_eq!(
        failure(c, "hotspot.set", json!({"name": "x".repeat(33)})),
        ("failed".into(), "Name: up to 32 characters".into())
    );
    act(
        c,
        "hotspot.set",
        json!({"name": "Mars Lab", "password": "correct-horse"}),
    )
    .unwrap();
    act(c, "hotspot.set", json!({"vpn": false})).unwrap();
    let settings = world.settings();
    assert_eq!(
        (&settings["name"], &settings["password"], &settings["vpn"]),
        (&json!("Mars Lab"), &json!("correct-horse"), &json!(false))
    );
    eventually(Duration::from_secs(3), || hotspot(core)["vpn"] == false);
    let made = act(c, "hotspot.random_password", json!({})).unwrap();
    assert!(is_password(made["password"].as_str().unwrap()));
}

fn draws_join_codes(c: &mut Client) {
    let qr = act(
        c,
        "hotspot.qr",
        json!({"text": "WIFI:T:WPA;S:Mars Lab;P:correct-horse;;"}),
    )
    .unwrap();
    let rows: Vec<&str> = qr["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r.as_str().unwrap())
        .collect();
    assert!(
        rows.iter().all(|r| r.chars().count() == rows.len()),
        "square"
    );
    assert!(
        rows[0].starts_with("#######"),
        "the corner mark: {}",
        rows[0]
    );
}

fn turns_off(world: &World, core: &Core, c: &mut Client) {
    assert_eq!(act(c, "hotspot.power", json!({"on": false})), Ok(json!({})));
    assert_eq!(world.bin_calls().last().unwrap(), STOP);
    assert!(!world.state_file().exists());
    eventually(Duration::from_secs(3), || hotspot(core)["running"] == false);
}

fn says_why_it_did_not_start(world: &World, c: &mut Client) {
    let bin = world.root.join("bin");
    fs::write(bin.join("missing"), "").unwrap();
    assert_eq!(
        failure(c, "hotspot.power", json!({"on": true})),
        ("failed".into(), NOT_INSTALLED.into())
    );
    fs::remove_file(bin.join("missing")).unwrap();
    fs::write(bin.join("stuck"), "").unwrap();
    write_state(
        world,
        &json!({"state": "failed", "detail": "No Wi-Fi adapter", "since": now() - 60.0}),
    );
    assert_eq!(
        failure(c, "hotspot.power", json!({"on": true})),
        ("failed".into(), "Couldn't start".into()),
        "nothing came up within 8 s, and the reason an earlier run left is not this one's"
    );
    fs::remove_file(bin.join("stuck")).unwrap();
    fs::remove_file(world.state_file()).unwrap();
    fs::write(bin.join("refused"), "").unwrap();
    let asked = Instant::now();
    assert_eq!(
        failure(c, "hotspot.power", json!({"on": true})),
        ("failed".into(), "No Wi-Fi adapter".into())
    );
    assert!(
        asked.elapsed() < REASON_COMES_WITHIN,
        "took {:?}",
        asked.elapsed()
    );
}

fn shows_why_a_run_gave_up_whoever_started_it(world: &World, core: &Core) {
    eventually(Duration::from_secs(3), || {
        hotspot(core)["error"] == "No Wi-Fi adapter"
    });
    let h = hotspot(core);
    assert_eq!(
        (&h["state"], &h["running"], &h["subtitle"]),
        (&json!("off"), &json!(false), &json!("Off"))
    );
    write_state(
        world,
        &json!({"state": "starting", "user": USER, "since": now()}),
    );
    eventually(Duration::from_secs(3), || {
        let h = hotspot(core);
        h["running"] == true && h["error"].is_null()
    });
    write_state(
        world,
        &json!({"state": "failed", "detail": "Couldn't set up ap0: busy", "user": USER,
                "since": now()}),
    );
    eventually(Duration::from_secs(3), || {
        hotspot(core)["error"] == "Couldn't set up ap0: busy"
    });
}

#[test]
fn the_hotspot_page_acts_through_systemd_and_its_settings_file() {
    let world = World::made_up("act");
    let bus = Bus::start(BusKind::System);
    let core = world.start_core(&bus, &[]);
    let mut c = core.client(Role::Ctl);
    let mut ui = core.client(Role::Ui);
    turns_on_with_first_settings(&world, &core, &mut c);
    lists_who_waits_and_who_is_on(&core, &mut ui);
    lets_in_and_hands_out_passes(&world, &core, &mut c);
    changes_settings_as_the_root_side_allows(&world, &core, &mut c);
    draws_join_codes(&mut c);
    turns_off(&world, &core, &mut c);
    says_why_it_did_not_start(&world, &mut c);
    shows_why_a_run_gave_up_whoever_started_it(&world, &core);
}

#[test]
fn a_run_that_gave_up_before_the_core_started_shows_no_reason() {
    let world = World::made_up("stale");
    write_state(
        &world,
        &json!({"state": "failed", "detail": "No Wi-Fi adapter", "user": USER,
                "since": now() - 60.0}),
    );
    let bus = Bus::start(BusKind::System);
    let core = world.start_core(&bus, &[]);
    let h = hotspot(&core);
    assert_eq!(
        (&h["state"], &h["running"], &h["error"]),
        (&json!("off"), &json!(false), &Value::Null)
    );
}

#[test]
fn an_observing_core_changes_nothing_but_draws_codes() {
    let world = World::made_up("observe");
    let bus = Bus::start(BusKind::System);
    let core = world.start_core(&bus, &["--observe"]);
    let mut c = core.client(Role::Ctl);
    for (verb, args) in [
        ("hotspot.power", json!({"on": true})),
        ("hotspot.set", json!({"vpn": false})),
        ("hotspot.pass_new", json!({})),
        ("hotspot.block", json!({"mac": PHONE})),
    ] {
        assert_eq!(failure(&mut c, verb, args).0, "denied", "{verb}");
    }
    assert!(act(&mut c, "hotspot.random_password", json!({})).is_ok());
    assert!(world.bin_calls().is_empty());
    assert!(!world.settings_file().exists());
}

type Said = Arc<Mutex<Vec<String>>>;

struct Notifications {
    said: Said,
    last_id: u32,
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Notifications {
    #[expect(
        clippy::too_many_arguments,
        reason = "the Notify method's arguments, as the specification has them"
    )]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "zbus hands a method its arguments owned"
    )]
    fn notify(
        &mut self,
        app_name: String,
        _replaces_id: u32,
        _app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        _expire_timeout: i32,
    ) -> u32 {
        self.last_id += 1;
        let key = hints
            .get("x-canonical-private-synchronous")
            .and_then(|key| String::try_from(key.clone()).ok())
            .unwrap_or_default();
        self.said.lock().unwrap().push(format!(
            "Notify {} {app_name}: {summary} ({body}) {actions:?} {key}",
            self.last_id
        ));
        self.last_id
    }

    fn close_notification(&self, id: u32) {
        self.said.lock().unwrap().push(format!("Close {id}"));
    }

    #[zbus(signal)]
    async fn action_invoked(emitter: &SignalEmitter<'_>, id: u32, key: &str) -> zbus::Result<()>;
}

struct NotificationServer {
    said: Said,
    connection: Connection,
    runtime: Runtime,
}

impl NotificationServer {
    fn serve(bus: &Bus) -> NotificationServer {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let said = Said::default();
        let server = Notifications {
            said: Arc::clone(&said),
            last_id: 0,
        };
        let connection = runtime.block_on(async {
            zbus::connection::Builder::address(bus.address.as_str())
                .unwrap()
                .name("org.freedesktop.Notifications")
                .unwrap()
                .serve_at("/org/freedesktop/Notifications", server)
                .unwrap()
                .build()
                .await
                .unwrap()
        });
        NotificationServer {
            said,
            connection,
            runtime,
        }
    }

    fn said(&self) -> Vec<String> {
        self.said.lock().unwrap().clone()
    }

    fn press(&self, id: u32, key: &str) {
        self.runtime.block_on(async {
            let emitter =
                SignalEmitter::new(&self.connection, "/org/freedesktop/Notifications").unwrap();
            Notifications::action_invoked(&emitter, id, key)
                .await
                .unwrap();
        });
    }
}

fn write_state(world: &World, state: &Value) {
    let written = world.root.join("run/state.json.new");
    fs::write(&written, state.to_string()).unwrap();
    fs::rename(&written, world.state_file()).unwrap();
}

#[test]
fn the_doorbell_rings_for_a_waiting_device_and_lets_it_in() {
    let world = World::made_up("doorbell");
    let notifications = NotificationServer::serve(&world.session);
    let bus = Bus::start(BusKind::System);
    let core = world.start_core(&bus, &[]);
    let mut c = core.client(Role::Ctl);
    act(&mut c, "hotspot.power", json!({"on": true})).unwrap();
    let rung = format!(
        "Notify 1 Personal Hotspot: Tab wants to join (AA:BB:CC:00:00:02) \
         [\"allow\", \"Allow\", \"block\", \"Block\"] mars-hotspot-{TABLET}"
    );
    eventually(Duration::from_secs(3), || {
        notifications.said().contains(&rung)
    });
    notifications.press(1, "allow");
    eventually(Duration::from_secs(3), || {
        world.settings()["allowed"] == json!([TABLET])
    });
    write_state(&world, &json!({"state": "on", "pending": []}));
    eventually(Duration::from_secs(3), || {
        notifications.said().last().map(String::as_str) == Some("Close 1")
    });
    assert_eq!(notifications.said().len(), 2, "{:?}", notifications.said());
}
