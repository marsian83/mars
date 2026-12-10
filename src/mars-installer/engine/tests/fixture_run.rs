#![expect(clippy::unwrap_used, reason = "tests stop at the first surprise")]

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use mars_core_proto::patch;
use mars_install_proto::PROTO;
use mars_installd::fixture::Fixture;
use mars_installd::server;
use mars_installd::server::AllowedPeers;
use mars_installd::server::SocketAccess;
use mars_installd::state::Install;
use serde_json::Value;
use serde_json::json;
use tempfile::TempDir;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::io::Lines;
use tokio::net::UnixStream;
use tokio::net::unix::OwnedReadHalf;
use tokio::net::unix::OwnedWriteHalf;
use tokio::task::JoinHandle;
use tokio::time;

const PATIENCE: Duration = Duration::from_secs(10);
const PASSPHRASE: &str = "violet anchor drifts under copper lanterns";
const BLANK_DISK: &str = "nvme-Example_NVMe_512GB_S6P7NF0R123456A";

struct Rig {
    dir: TempDir,
    socket: PathBuf,
    engine: JoinHandle<()>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.engine.abort();
    }
}

fn shipped_fixture(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures")
        .join(name);
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

const XKB_RULES: &str = "! layout\n  us              English (US)\n\n! variant\n  intl            us: English (US, intl., with dead keys)\n";
const MODEL_MAP: &str = "us\tus\tpc105\t-\tterminate:ctrl_alt_bksp\n";
const ZONE_TABLE: &str = "DE\t+5230+01322\tEurope/Berlin\tmost of Germany\n";

fn quick(mut fixture: Value, dir: &Path) -> Value {
    let zoneinfo = dir.join("zoneinfo");
    let keymaps = dir.join("keymaps");
    fs::create_dir_all(zoneinfo.join("Europe")).unwrap();
    fs::write(zoneinfo.join("Europe/Berlin"), b"TZif2").unwrap();
    fs::write(zoneinfo.join("zone.tab"), ZONE_TABLE).unwrap();
    fs::create_dir_all(&keymaps).unwrap();
    fs::write(keymaps.join("us.map.gz"), b"").unwrap();
    let xkb_rules = dir.join("base.lst");
    let model_map = dir.join("kbd-model-map");
    fs::write(&xkb_rules, XKB_RULES).unwrap();
    fs::write(&model_map, MODEL_MAP).unwrap();
    fixture["timing"] = json!({
        "tick_ms": 1, "scan_ms": 0, "plan_ms": 0, "step_ms": 1,
        "copy_seconds": 0, "shrink_seconds": 0, "check_shrink_seconds": 0
    });
    fixture["answers"] = json!({
        "xkb_rules": xkb_rules,
        "kbd_model_map": model_map,
        "zoneinfo_dir": zoneinfo,
        "keymaps_dir": keymaps,
        "locales": ["en_US.UTF-8"],
        "installer_data": installer_data(dir)
    });
    fixture
}

const MARS_SCHEME: &str = "name = \"Mars\"\n[colors]\nbg = \"#121212\"\naccent = \"#FF8A4C\"\n";

fn installer_data(dir: &Path) -> PathBuf {
    let data = dir.join("installer");
    fs::create_dir_all(data.join("themes")).unwrap();
    fs::write(data.join("themes/mars.toml"), MARS_SCHEME).unwrap();
    data
}

fn start(name: &str) -> Rig {
    start_with(shipped_fixture(name))
}

fn start_with(fixture: Value) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let fixture_path = dir.path().join("fixture.json");
    let fixture = quick(fixture, dir.path());
    fs::write(&fixture_path, serde_json::to_vec(&fixture).unwrap()).unwrap();
    let fixture = Fixture::load(&fixture_path).unwrap();
    let socket = dir.path().join("engine.sock");
    let access = SocketAccess {
        mode: 0o600,
        group: None,
    };
    let listener = server::listen(&socket, access).unwrap();
    let uid = fs::metadata("/proc/self").unwrap().uid();
    let install = Install::new(fixture.rules, fixture.unfinished);
    let steps = Arc::new(fixture.steps);
    let engine = tokio::spawn(async move {
        server::serve(steps, install, listener, AllowedPeers::only(uid))
            .await
            .unwrap();
    });
    Rig {
        dir,
        socket,
        engine,
    }
}

struct Client {
    lines: Lines<BufReader<OwnedReadHalf>>,
    writer: OwnedWriteHalf,
    state: Value,
    next_id: u64,
}

impl Client {
    async fn connect(rig: &Rig) -> Self {
        let stream = UnixStream::connect(&rig.socket).await.unwrap();
        let (reader, writer) = stream.into_split();
        Self {
            lines: BufReader::new(reader).lines(),
            writer,
            state: Value::Null,
            next_id: 0,
        }
    }

    async fn greeted(rig: &Rig, role: &str) -> (Self, bool) {
        let mut client = Self::connect(rig).await;
        let id = client
            .send(json!({"t": "hello", "proto": PROTO, "role": role}))
            .await;
        assert_eq!(client.reply(id).await, Value::Null);
        let control = client.until(|msg| msg["t"] == "control").await;
        client.until(|msg| msg["t"] == "state").await;
        (client, control["yours"] == true)
    }

    async fn write_raw(&mut self, bytes: &[u8]) {
        self.writer.write_all(bytes).await.unwrap();
        self.writer.flush().await.unwrap();
    }

    async fn send(&mut self, mut request: Value) -> u64 {
        self.next_id += 1;
        request["id"] = json!(self.next_id);
        let mut line = serde_json::to_vec(&request).unwrap();
        line.push(b'\n');
        self.write_raw(&line).await;
        self.next_id
    }

    async fn next(&mut self) -> Option<Value> {
        let line = time::timeout(PATIENCE, self.lines.next_line())
            .await
            .expect("the engine went quiet")
            .ok()??;
        let msg: Value = serde_json::from_str(&line).unwrap();
        match msg["t"].as_str() {
            Some("state") => self.state = msg["state"].clone(),
            Some("state_patch") => patch::apply(&mut self.state, &msg["patch"]),
            _ => {}
        }
        Some(msg)
    }

    async fn until(&mut self, wanted: impl Fn(&Value) -> bool) -> Value {
        loop {
            let msg = self.next().await.expect("the engine hung up");
            if wanted(&msg) {
                return msg;
            }
        }
    }

    async fn reply(&mut self, id: u64) -> Value {
        let reply = self
            .until(|msg| msg["t"] == "reply" && msg["id"] == id)
            .await;
        reply.get("refused").cloned().unwrap_or(Value::Null)
    }

    async fn request(&mut self, request: Value) -> Value {
        let id = self.send(request).await;
        self.reply(id).await
    }

    async fn phase_reaches(&mut self, phase: &str) {
        self.state_shows(|state| state["phase"] == phase).await;
    }

    async fn state_shows(&mut self, wanted: impl Fn(&Value) -> bool) {
        while !wanted(&self.state) {
            self.next().await.expect("the engine hung up");
        }
    }

    async fn answer(&mut self, answer: Value) {
        let refused = self.request(json!({"t": "answer", "answer": answer})).await;
        assert_eq!(refused, Value::Null, "{answer}");
    }

    async fn wait_for_hangup(&mut self) {
        while self.next().await.is_some() {}
    }
}

async fn answer_everything(client: &mut Client) {
    client
        .answer(json!({"kind": "keyboard", "layout": "us", "keymap": "us"}))
        .await;
    client
        .answer(json!({"kind": "language", "locale": "en_US.UTF-8"}))
        .await;
    client
        .answer(json!({"kind": "timezone", "zone": "Europe/Berlin"}))
        .await;
    client
        .answer(json!({"kind": "hostname", "name": "alice-laptop"}))
        .await;
    client
        .answer(json!({"kind": "user", "name": "alice", "full_name": "Alice Example", "password": "hunter2"}))
        .await;
    client
        .answer(json!({"kind": "disk_passphrase", "value": PASSPHRASE, "repeat": PASSPHRASE}))
        .await;
}

async fn reviewed_plan(client: &mut Client) -> (u64, String, String) {
    let disk = client.until(|msg| msg["t"] == "scan").await["machine"]["disks"][0].clone();
    assert_eq!(disk["id"], BLANK_DISK);
    let id = client
        .send(json!({
            "t": "plan", "disk": disk["id"], "sequence": disk["sequence"],
            "kind": "whole", "encrypt": true
        }))
        .await;
    let plan = client.until(|msg| msg["t"] == "plan").await;
    assert_eq!(client.reply(id).await, Value::Null);
    let plan_id = plan["plan_id"].as_u64().unwrap();
    let digest = plan["plan"]["digest"].as_str().unwrap().to_owned();
    let word = plan["plan"]["typed_word"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    (plan_id, digest, word)
}

#[tokio::test]
async fn a_whole_disk_install_runs_from_hello_to_done() {
    let rig = start("blank-512gb-nvme.json");
    let (mut alice, controls) = Client::greeted(&rig, "gui").await;
    assert!(controls);
    let (plan_id, digest, word) = reviewed_plan(&mut alice).await;
    assert_eq!(word, "");
    let wrong = alice
        .request(
            json!({"t": "confirm", "plan_id": plan_id, "plan_digest": digest, "typed": "erase"}),
        )
        .await;
    assert_eq!(wrong["code"], "typed_word_wrong");
    let refused = alice
        .request(json!({"t": "confirm", "plan_id": plan_id, "plan_digest": digest, "typed": word}))
        .await;
    assert_eq!(refused, Value::Null);
    answer_everything(&mut alice).await;
    let key = alice.until(|msg| msg["t"] == "recovery_key").await;
    assert!(key["key"].as_str().is_some_and(|key| !key.is_empty()));
    assert_eq!(
        alice.request(json!({"t": "recovery_key_saved"})).await,
        Value::Null
    );
    assert_eq!(alice.request(json!({"t": "finish"})).await, Value::Null);
    alice.phase_reaches("done").await;
    assert_eq!(alice.state["disk_effect"]["t"], "changed_safely");
    assert_eq!(alice.state["steps"]["finalize"]["state"], "done");
    assert_eq!(alice.state["steps"]["shrink"]["state"], "skipped");
}

#[tokio::test]
async fn control_moves_only_when_taken() {
    let rig = start("blank-512gb-nvme.json");
    let (mut alice, alice_controls) = Client::greeted(&rig, "gui").await;
    let (mut bob, bob_controls) = Client::greeted(&rig, "text").await;
    assert!(alice_controls && !bob_controls);
    assert_eq!(
        bob.request(json!({"t": "rescan"})).await["code"],
        "not_controller"
    );
    assert_eq!(bob.request(json!({"t": "take_control"})).await, Value::Null);
    let lost = alice.until(|msg| msg["t"] == "control").await;
    assert_eq!(lost["yours"], false);
    assert_eq!(
        alice.request(json!({"t": "rescan"})).await["code"],
        "not_controller"
    );
    bob.phase_reaches("scanning").await;
    assert_eq!(bob.request(json!({"t": "rescan"})).await, Value::Null);
}

#[tokio::test]
async fn a_newcomer_gets_the_whole_picture() {
    let rig = start("blank-512gb-nvme.json");
    let (mut alice, _) = Client::greeted(&rig, "gui").await;
    let (plan_id, _, _) = reviewed_plan(&mut alice).await;
    alice.phase_reaches("reviewing").await;
    let mut charlie = Client::connect(&rig).await;
    let id = charlie
        .send(json!({"t": "hello", "proto": PROTO, "role": "text"}))
        .await;
    assert_eq!(charlie.reply(id).await, Value::Null);
    let plan = charlie.until(|msg| msg["t"] == "plan").await;
    assert_eq!(plan["plan_id"], plan_id);
    assert_eq!(charlie.state["phase"], "reviewing");
    assert_eq!(charlie.state["plan_id"], plan_id);
}

#[tokio::test]
async fn bad_clients_are_answered_or_dropped_and_the_engine_goes_on() {
    let rig = start("blank-512gb-nvme.json");

    let mut before_hello = Client::connect(&rig).await;
    assert_eq!(
        before_hello.request(json!({"t": "rescan"})).await["code"],
        "hello_first"
    );
    assert_eq!(
        before_hello
            .request(json!({"t": "hello", "proto": 99, "role": "gui"}))
            .await["code"],
        "proto_mismatch"
    );

    let mut unknown_request = Client::connect(&rig).await;
    unknown_request
        .write_raw(b"{\"id\": 7, \"t\": \"format_everything\"}\n")
        .await;
    assert_eq!(unknown_request.reply(7).await["code"], "bad_message");

    let mut garbage = Client::connect(&rig).await;
    garbage.write_raw(b"this is not json\n").await;
    garbage.wait_for_hangup().await;

    let mut huge = Client::connect(&rig).await;
    huge.write_raw(&vec![b'x'; 70 * 1024]).await;
    huge.wait_for_hangup().await;

    let mut cut_off = Client::connect(&rig).await;
    cut_off.write_raw(b"{\"id\": 1, \"t\": \"hel").await;
    drop(cut_off);

    let (mut alice, controls) = Client::greeted(&rig, "gui").await;
    assert!(controls);
    alice.phase_reaches("scanning").await;
    assert_eq!(alice.request(json!({"t": "rescan"})).await, Value::Null);
    assert!(rig.dir.path().exists());
}

#[tokio::test]
async fn a_copy_failing_at_sixty_percent_offers_retry_and_then_finishes() {
    let rig = start("copy-fails-at-60.json");
    let (mut alice, _) = Client::greeted(&rig, "gui").await;
    let (plan_id, digest, word) = reviewed_plan(&mut alice).await;
    let refused = alice
        .request(json!({"t": "confirm", "plan_id": plan_id, "plan_digest": digest, "typed": word}))
        .await;
    assert_eq!(refused, Value::Null);
    alice.phase_reaches("failed").await;
    let failure = &alice.state["failure"];
    assert_eq!(failure["code"], "verify_failed");
    assert_eq!(failure["step"], "write_image");
    assert_eq!(failure["actions"], json!(["retry", "cancel", "save_log"]));
    assert_eq!(failure["detail"]["tool"], "mars-write-image --verify");
    assert_eq!(alice.request(json!({"t": "retry"})).await, Value::Null);
    alice.state_shows(|state| state["failure"].is_null()).await;
    answer_everything(&mut alice).await;
    alice.until(|msg| msg["t"] == "recovery_key").await;
    assert_eq!(
        alice.request(json!({"t": "recovery_key_saved"})).await,
        Value::Null
    );
    assert_eq!(alice.request(json!({"t": "finish"})).await, Value::Null);
    alice.phase_reaches("done").await;
}

#[tokio::test]
async fn a_bitlocker_laptop_offers_the_whole_disk_but_refuses_the_shrink() {
    let rig = start("windows-11-laptop.json");
    let (mut alice, _) = Client::greeted(&rig, "gui").await;
    let disk = alice.until(|msg| msg["t"] == "scan").await["machine"]["disks"][0].clone();
    assert_eq!(disk["whole"]["state"], "available");
    let shrink = alice
        .request(json!({
            "t": "plan", "disk": disk["id"], "sequence": disk["sequence"],
            "kind": "shrink", "partition": 3, "keeps_bytes": 500_000_000_000_u64, "encrypt": true
        }))
        .await;
    assert_eq!(shrink["code"], "disk_refused");
    assert_eq!(shrink["why"]["code"], "bitlocker");
}

#[tokio::test]
async fn an_unsaved_recovery_key_follows_control() {
    let rig = start("blank-512gb-nvme.json");
    let (mut alice, _) = Client::greeted(&rig, "gui").await;
    let (plan_id, digest, word) = reviewed_plan(&mut alice).await;
    let refused = alice
        .request(json!({"t": "confirm", "plan_id": plan_id, "plan_digest": digest, "typed": word}))
        .await;
    assert_eq!(refused, Value::Null);
    answer_everything(&mut alice).await;
    let shown = alice.until(|msg| msg["t"] == "recovery_key").await;
    let (mut bob, _) = Client::greeted(&rig, "text").await;
    assert_eq!(bob.request(json!({"t": "take_control"})).await, Value::Null);
    let resent = bob.until(|msg| msg["t"] == "recovery_key").await;
    assert_eq!(resent["key"], shown["key"]);
    assert_eq!(
        bob.request(json!({"t": "recovery_key_saved"})).await,
        Value::Null
    );
    assert_eq!(bob.request(json!({"t": "finish"})).await, Value::Null);
    bob.phase_reaches("done").await;
}

fn with_a_mars_to_repair() -> Value {
    let mut fixture = shipped_fixture("blank-512gb-nvme.json");
    fixture["repair"] = json!({
        "found": [{
            "disk": BLANK_DISK, "model": "Example NVMe 512GB",
            "root_path": "/dev/nvme0n1p2", "encrypted": true
        }],
        "passphrase": PASSPHRASE,
        "undo_points": [{"number": 4, "when": 1_765_000_000, "kind": "update", "kernel": null}]
    });
    fixture
}

#[tokio::test]
async fn a_repair_unlocks_fixes_startup_and_leaves() {
    let rig = start_with(with_a_mars_to_repair());
    let (mut alice, _) = Client::greeted(&rig, "gui").await;
    alice.phase_reaches("scanning").await;
    let repair = |action: Value| json!({"t": "repair", "action": action});
    assert_eq!(
        alice.request(repair(json!({"kind": "start"}))).await,
        Value::Null
    );
    alice
        .state_shows(|state| state["repair"]["found"][0]["disk"] == BLANK_DISK)
        .await;
    let wrong = alice
        .request(repair(
            json!({"kind": "unlock", "disk": BLANK_DISK, "secret": "not it"}),
        ))
        .await;
    assert_eq!(wrong["code"], "wrong_secret");
    let right = alice
        .request(repair(
            json!({"kind": "unlock", "disk": BLANK_DISK, "secret": PASSPHRASE}),
        ))
        .await;
    assert_eq!(right, Value::Null);
    alice
        .state_shows(|state| state["repair"]["unlocked"]["undo_points"][0]["number"] == 4)
        .await;
    assert_eq!(
        alice.request(repair(json!({"kind": "fix_startup"}))).await,
        Value::Null
    );
    alice
        .state_shows(|state| state["repair"]["task"]["status"]["state"] == "done")
        .await;
    assert_eq!(
        alice.request(repair(json!({"kind": "leave"}))).await,
        Value::Null
    );
    alice.phase_reaches("scanning").await;
}

#[tokio::test]
async fn the_catalog_is_the_engine_s_own_lists() {
    let rig = start("blank-512gb-nvme.json");
    let mut alice = Client::connect(&rig).await;
    alice
        .send(json!({"t": "hello", "proto": PROTO, "role": "gui"}))
        .await;
    let catalog = alice.until(|msg| msg["t"] == "catalog").await;
    assert_eq!(
        catalog["keyboards"],
        json!([
            {"layout": "us", "variant": "", "name": "English (US)", "console_keymap": "us"},
            {"layout": "us", "variant": "intl",
                "name": "English (US, intl., with dead keys)", "console_keymap": "us"}
        ])
    );
    assert_eq!(
        catalog["zones"],
        json!([{"id": "Europe/Berlin", "country_code": "DE"}])
    );
    assert_eq!(catalog["locales"], json!(["en_US.UTF-8"]));
}

fn with_a_stick() -> Value {
    let mut fixture = shipped_fixture("blank-512gb-nvme.json");
    let mut stick = fixture["machine"]["disks"][0].clone();
    stick["id"] = json!("usb-Example_Stick_0001");
    stick["path"] = json!("/dev/sda");
    stick["transport"] = json!("usb");
    stick["removable"] = json!(true);
    stick["partitions"] = json!([{
        "path": "/dev/sda1", "number": 1, "start_bytes": 1_048_576, "size_bytes": 8_589_934_592_u64,
        "contents": {"kind": "filesystem", "fs": "exfat", "label": "STICK"}
    }]);
    fixture["machine"]["disks"]
        .as_array_mut()
        .unwrap()
        .push(stick);
    fixture
}

#[tokio::test]
async fn only_an_offered_stick_takes_the_log() {
    let rig = start_with(with_a_stick());
    let (mut alice, _) = Client::greeted(&rig, "gui").await;
    let offered = alice
        .until(|msg| msg["t"] == "log_targets" && msg["targets"][0].is_object())
        .await;
    assert_eq!(
        offered["targets"],
        json!([{"device": "/dev/sda1", "label": "STICK", "size_bytes": 8_589_934_592_u64, "fs": "exfat"}])
    );
    assert_eq!(
        alice
            .request(json!({"t": "save_log", "to": "/dev/sda1"}))
            .await,
        Value::Null
    );
    assert_ne!(
        alice
            .request(json!({"t": "save_log", "to": "/dev/nvme0n1p1"}))
            .await,
        Value::Null
    );
}

#[tokio::test]
async fn a_repair_terminal_says_which_screen_it_is_on_until_it_is_closed() {
    let rig = start_with(with_a_mars_to_repair());
    let (mut alice, _) = Client::greeted(&rig, "gui").await;
    alice.phase_reaches("scanning").await;
    let repair = |action: Value| json!({"t": "repair", "action": action});
    alice.request(repair(json!({"kind": "start"}))).await;
    alice
        .state_shows(|state| state["repair"]["found"][0]["disk"] == BLANK_DISK)
        .await;
    alice
        .request(repair(
            json!({"kind": "unlock", "disk": BLANK_DISK, "secret": PASSPHRASE}),
        ))
        .await;
    alice
        .state_shows(|state| state["repair"]["unlocked"].is_object())
        .await;
    assert_eq!(
        alice
            .request(repair(json!({"kind": "open_terminal"})))
            .await,
        Value::Null
    );
    alice
        .state_shows(|state| state["repair"]["terminal"] == json!({"open": true, "vt": 3}))
        .await;
    assert_eq!(
        alice
            .request(repair(json!({"kind": "close_terminal"})))
            .await,
        Value::Null
    );
    alice
        .state_shows(|state| state["repair"]["terminal"] == json!({"open": false, "vt": 3}))
        .await;
}

#[tokio::test]
async fn the_catalog_lists_the_themes_and_the_state_shows_what_was_answered() {
    let rig = start("blank-512gb-nvme.json");
    let mut alice = Client::connect(&rig).await;
    let id = alice
        .send(json!({"t": "hello", "proto": PROTO, "role": "gui"}))
        .await;
    assert_eq!(alice.reply(id).await, Value::Null);
    let catalog = alice.until(|msg| msg["t"] == "catalog").await;
    assert_eq!(
        catalog["themes"],
        json!([{"id": "mars", "name": "Mars", "dark": true,
                "colors": {"accent": "#FF8A4C", "bg": "#121212"}}])
    );
    assert!(alice.state["answer_values"]["theme"].is_null());
    alice.answer(json!({"kind": "theme", "name": "mars"})).await;
    assert_eq!(
        alice
            .request(json!({"t": "answer", "answer": {"kind": "theme", "name": "nord"}}))
            .await["code"],
        "answer_rejected"
    );
    alice
        .answer(json!({"kind": "wifi", "copy_profile": true}))
        .await;
    answer_everything(&mut alice).await;
    alice
        .state_shows(|state| state["answer_values"]["user"]["name"] == "alice")
        .await;
    let values = &alice.state["answer_values"];
    assert_eq!(values["theme"], "mars");
    assert_eq!(values["wifi_ssid"], "Home");
    assert_eq!(values["hostname"], "alice-laptop");
    assert_eq!(values["keyboard"], json!({"layout": "us", "variant": ""}));
    assert_eq!(values["user"]["full_name"], "Alice Example");
    assert!(!values.to_string().contains("hunter2"));
}

#[tokio::test]
async fn copying_wifi_with_no_network_connected_is_refused() {
    let mut fixture = shipped_fixture("blank-512gb-nvme.json");
    fixture["network"] = json!({"connected_wifi": null});
    let rig = start_with(fixture);
    let (mut alice, _) = Client::greeted(&rig, "gui").await;
    let refused = alice
        .request(json!({"t": "answer", "answer": {"kind": "wifi", "copy_profile": true}}))
        .await;
    assert_eq!(
        refused,
        json!({"code": "answer_rejected", "problems": ["not_connected"]})
    );
    alice
        .answer(json!({"kind": "wifi", "copy_profile": false}))
        .await;
    alice
        .state_shows(|state| state["answers"]["wifi"]["state"] == "valid")
        .await;
    assert!(alice.state["answer_values"]["wifi_ssid"].is_null());
}

#[tokio::test]
async fn a_password_with_quotes_and_accents_is_taken_and_scored_for_the_disk() {
    let rig = start("blank-512gb-nvme.json");
    let (mut alice, _) = Client::greeted(&rig, "gui").await;
    let refused = alice
        .request(json!({"t": "check_passphrase", "same_as_login": true}))
        .await;
    assert_eq!(refused["problems"], json!(["user_first"]));
    let password = "Zoë said \"open sesame\" to the copper lantern";
    alice
        .answer(
            json!({"kind": "user", "name": "alice", "full_name": "Zoë Ångström",
                       "password": password}),
        )
        .await;
    let id = alice
        .send(json!({"t": "check_passphrase", "same_as_login": true}))
        .await;
    let strength = alice
        .until(|msg| msg["t"] == "passphrase_strength" && msg["id"] == id)
        .await;
    assert_eq!(alice.reply(id).await, Value::Null);
    assert_eq!(strength["weak"], false);
    let typed = alice
        .send(json!({"t": "check_passphrase", "value": password}))
        .await;
    let same = alice
        .until(|msg| msg["t"] == "passphrase_strength" && msg["id"] == typed)
        .await;
    assert_eq!(same["feedback"][0], "same_as_login");
    assert_eq!(
        alice
            .request(json!({"t": "check_passphrase", "value": "x", "same_as_login": true}))
            .await["code"],
        "bad_message"
    );
}
