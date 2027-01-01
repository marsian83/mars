#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::collections::{BTreeSet, HashMap};
use std::env;
use std::fs;
use std::io::{Read, Write};
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use common::{Core, LONG_WAIT, die_with_parent, eventually, snap};
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use serde_json::{Value, json};

const CONF: &str = r#"
context.properties = { core.daemon = true core.name = pipewire-0 support.dbus = false }
context.spa-libs = { audio.convert.* = audioconvert/libspa-audioconvert audio.adapt = audioconvert/libspa-audioconvert
                     support.* = support/libspa-support }
context.modules = [
  { name = libpipewire-module-protocol-native } { name = libpipewire-module-metadata }
  { name = libpipewire-module-spa-node-factory } { name = libpipewire-module-client-node }
  { name = libpipewire-module-access args = { } } { name = libpipewire-module-adapter }
]
context.objects = [
  { factory = metadata args = { metadata.name = default } }
  { factory = spa-node-factory args = { factory.name = support.node.driver node.name = Dummy-Driver priority.driver = 20000 } }
  { factory = adapter args = { factory.name = support.null-audio-sink node.name = t_sink_a node.description = "Desk Speakers"
      media.class = Audio/Sink audio.position = [ FL FR ] } }
  { factory = adapter args = { factory.name = support.null-audio-sink node.name = t_sink_b node.description = "Desk Speakers"
      media.class = Audio/Sink audio.position = [ FL FR ] } }
  { factory = adapter args = { factory.name = support.null-audio-sink node.name = t_fx node.description = "Effects"
      media.class = Audio/Sink audio.position = [ FL FR ] node.link-group = fx } }
  { factory = adapter args = { factory.name = support.null-audio-sink node.name = t_mic node.description = "Desk Mic"
      media.class = Audio/Source audio.position = [ MONO ] } }
  { factory = adapter args = { factory.name = support.null-audio-sink node.name = t_app application.name = "Song Player"
      media.class = Stream/Output/Audio audio.position = [ FL FR ] node.always-process = true
      node.param.PortConfig = { direction = Input mode = dsp
        format = { mediaType = audio mediaSubtype = raw format = F32P rate = 48000 channels = 2 position = [ FL FR ] } } } }
]
"#;

fn have(tool: &str) -> bool {
    env::var_os("PATH").is_some_and(|p| env::split_paths(&p).any(|d| d.join(tool).is_file()))
}

struct PipeWire {
    dir: PathBuf,
    child: Option<Child>,
}

impl PipeWire {
    fn start(dir: &Path) -> PipeWire {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("pw.conf"), CONF).unwrap();
        let mut pw = PipeWire {
            dir: dir.to_path_buf(),
            child: None,
        };
        pw.spawn();
        pw
    }

    fn spawn(&mut self) {
        fs::remove_file(self.dir.join("pipewire-0")).ok();
        let mut cmd = Command::new("pipewire");
        cmd.arg("-c").arg(self.dir.join("pw.conf"));
        cmd.env("PIPEWIRE_RUNTIME_DIR", &self.dir)
            .env_remove("PIPEWIRE_REMOTE")
            .env("DBUS_SESSION_BUS_ADDRESS", "disabled:");
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        die_with_parent(&mut cmd);
        self.child = Some(cmd.spawn().expect("pipewire starts"));
        let sock = self.dir.join("pipewire-0");
        eventually(LONG_WAIT, || sock.exists());
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            child.kill().ok();
            child.wait().ok();
        }
    }

    fn tool(&self, args: &[&str]) {
        let ok = Command::new(args[0])
            .args(&args[1..])
            .env("PIPEWIRE_RUNTIME_DIR", &self.dir)
            .env_remove("PIPEWIRE_REMOTE")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success();
        assert!(ok, "{args:?}");
    }
}

impl Drop for PipeWire {
    fn drop(&mut self) {
        self.stop();
        fs::remove_dir_all(&self.dir).ok();
    }
}

type Sent = Arc<Mutex<BTreeSet<(String, u32)>>>;

const COPY_CHUNK: usize = 64 * 1024;
const MESSAGE_HEADER_SIZE: usize = 16;

fn proxy(listen: &Path, upstream: PathBuf, sent: Sent) {
    let listener = UnixListener::bind(listen).unwrap();
    thread::spawn(move || {
        for client in listener.incoming() {
            let Ok(client) = client else { return };
            let Ok(server) = UnixStream::connect(&upstream) else {
                continue;
            };
            let (client_copy, server_copy) =
                (client.try_clone().unwrap(), server.try_clone().unwrap());
            thread::spawn(move || copy_replies(server_copy, client_copy));
            let sent = Arc::clone(&sent);
            thread::spawn(move || log_requests(client, server, &sent));
        }
    });
}

fn copy_replies(mut server: UnixStream, mut client: UnixStream) {
    let mut chunk = vec![0u8; COPY_CHUNK];
    while let Ok(n) = server.read(&mut chunk) {
        if n == 0 || client.write_all(&chunk[..n]).is_err() {
            break;
        }
    }
    client.shutdown(Shutdown::Both).ok();
}

fn log_requests(mut client: UnixStream, mut server: UnixStream, sent: &Sent) {
    let mut types: HashMap<u32, String> = HashMap::from([
        (0, "core".into()),
        (1, "client".into()),
        (2, "registry".into()),
    ]);
    let mut pending = Vec::new();
    let mut chunk = vec![0u8; COPY_CHUNK];
    loop {
        let n = match client.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        pending.extend_from_slice(&chunk[..n]);
        while let Some(size) = whole_message_size(&pending) {
            let target = u32::from_le_bytes(pending[0..4].try_into().unwrap());
            let opcode = u32::from_le_bytes(pending[4..8].try_into().unwrap()) >> 24;
            let ty = types
                .get(&target)
                .cloned()
                .unwrap_or_else(|| format!("unknown {target}"));
            if ty == "registry" && opcode == 1 {
                let (new_id, interface) = bound(&pending[MESSAGE_HEADER_SIZE..size]);
                types.insert(new_id, interface);
            }
            sent.lock().unwrap().insert((ty, opcode));
            pending.drain(..size);
        }
        if server.write_all(&chunk[..n]).is_err() {
            break;
        }
    }
    server.shutdown(Shutdown::Both).ok();
}

fn whole_message_size(pending: &[u8]) -> Option<usize> {
    if pending.len() < MESSAGE_HEADER_SIZE {
        return None;
    }
    let opcode_and_size = u32::from_le_bytes(pending[4..8].try_into().unwrap());
    let size = MESSAGE_HEADER_SIZE + usize::try_from(opcode_and_size & 0x00ff_ffff).unwrap();
    (pending.len() >= size).then_some(size)
}

fn bound(body: &[u8]) -> (u32, String) {
    let fields = &body[8..];
    let name_len = usize::try_from(u32::from_le_bytes(fields[16..20].try_into().unwrap())).unwrap();
    let name = String::from_utf8_lossy(&fields[24..24 + name_len - 1]).to_string();
    let after_name = 24 + ((name_len + 7) & !7);
    let new_id_at = after_name + 16 + 8;
    let new_id = u32::from_le_bytes(fields[new_id_at..new_id_at + 4].try_into().unwrap());
    (new_id, name.rsplit(':').next().unwrap().to_string())
}

fn audio(core: &Core) -> Value {
    snap(&core.socket(), "audio")
}

fn rows(core: &Core, topic: &str) -> Vec<Value> {
    snap(&core.socket(), topic)
        .as_array()
        .cloned()
        .unwrap_or_default()
}

const QUIET_AFTER_LAST_CHECK: Duration = Duration::from_millis(200);

fn set_default_sink(pw: &PipeWire, node_name: &str) {
    let value = format!(r#"{{"name":"{node_name}"}}"#);
    pw.tool(&[
        "pw-metadata",
        "0",
        "default.audio.sink",
        &value,
        "Spa:String:JSON",
    ]);
}

fn set_props(pw: &PipeWire, node: u64, props: &str) {
    pw.tool(&["pw-cli", "set-param", &node.to_string(), "Props", props]);
}

fn lists_offered_sinks_numbered(core: &Core) -> u64 {
    let a = audio(core);
    assert_eq!(a["sink"], Value::Null, "{a}");
    assert_eq!(
        a["bar"],
        json!({"glyph": "\u{F026}", "tooltip": "Volume: 0%"})
    );
    let sinks = rows(core, "audio.sinks");
    let labels: Vec<&str> = sinks.iter().map(|r| r["label"].as_str().unwrap()).collect();
    assert_eq!(labels, ["Desk Speakers 1", "Desk Speakers 2"], "{sinks:?}");
    assert_eq!(rows(core, "audio.sources")[0]["label"], "Desk Mic");
    sinks[0]["node"].as_u64().unwrap()
}

fn reads_first_channel_cubic_and_mute(pw: &PipeWire, core: &Core, sink: u64) {
    set_default_sink(pw, "t_sink_a");
    eventually(LONG_WAIT, || audio(core)["sink"]["node"] == sink);
    assert_eq!(rows(core, "audio.sinks")[0]["default"], true);
    set_props(pw, sink, "{ channelVolumes: [ 0.2, 0.6 ] }");
    eventually(LONG_WAIT, || {
        audio(core)["sink"]["volume"] == json!(0.584_803_550_547_323_7)
    });
    let a = audio(core);
    assert_eq!(a["sink"]["percent"], "58%");
    assert_eq!(
        a["bar"],
        json!({"glyph": "\u{F027}", "tooltip": "Volume: 58%"})
    );
    set_props(pw, sink, "{ mute: true }");
    eventually(LONG_WAIT, || audio(core)["sink"]["muted"] == true);
    assert_eq!(audio(core)["bar"]["tooltip"], "Muted");
    assert_eq!(audio(core)["sink"]["tip"], "Unmute");
}

fn refuses_every_write(core: &Core) {
    let mut ui = core.client(Role::Ui);
    for verb in [
        "audio.set",
        "audio.nudge",
        "audio.toggle_mute",
        "audio.default",
        "audio.microphones",
    ] {
        let e = ui
            .call(verb, json!({"kind": "sink", "volume": 0.5}))
            .unwrap()
            .unwrap_err();
        assert_eq!(e.code, "denied", "{verb}");
    }
}

fn follows_pipewire_away_and_back(pw: &mut PipeWire, core: &Core) {
    pw.stop();
    eventually(LONG_WAIT, || audio(core)["ready"] == false);
    assert_eq!(audio(core)["missing"], true);
    pw.spawn();
    eventually(Duration::from_secs(10), || audio(core)["ready"] == true);
    assert_eq!(rows(core, "audio.sinks").len(), 2);
}

fn sent_only_reads(sent: &Sent) {
    let sent = sent.lock().unwrap().clone();
    let reads: BTreeSet<(String, u32)> = [
        ("core", 1),
        ("core", 2),
        ("core", 3),
        ("core", 5),
        ("client", 2),
        ("registry", 1),
        ("Node", 2),
        ("Device", 2),
    ]
    .into_iter()
    .map(|(t, o)| (t.to_string(), o))
    .collect();
    let extra: Vec<_> = sent.difference(&reads).collect();
    assert!(
        extra.is_empty(),
        "core sent more than reads: {extra:?} (all: {sent:?})"
    );
    assert!(sent.contains(&("Node".into(), 2)), "{sent:?}");
}

#[test]
fn reads_a_private_pipewire_and_never_sets_anything() {
    if !(have("pipewire") && have("pw-cli") && have("pw-metadata")) {
        eprintln!("skipped: pipewire, pw-cli or pw-metadata isn't installed");
        return;
    }
    let base = env::temp_dir().join(format!("mars-pw-{}", std::process::id()));
    let mut pw = PipeWire::start(&base.join("pw"));
    let front = base.join("proxy");
    fs::create_dir_all(&front).unwrap();
    let sent: Sent = Arc::default();
    proxy(
        &front.join("pipewire-0"),
        base.join("pw/pipewire-0"),
        Arc::clone(&sent),
    );
    let core = Core::start_with(
        &["--modules", "audio", "--observe"],
        &[
            ("PIPEWIRE_RUNTIME_DIR", front.to_str().unwrap()),
            ("PIPEWIRE_REMOTE", ""),
        ],
    );
    eventually(LONG_WAIT, || audio(&core)["ready"] == true);

    let sink = lists_offered_sinks_numbered(&core);
    reads_first_channel_cubic_and_mute(&pw, &core, sink);
    set_default_sink(&pw, "t_fx");
    eventually(LONG_WAIT, || rows(&core, "audio.sinks").len() == 3);
    assert_eq!(audio(&core)["sink"]["label"], "Effects");
    refuses_every_write(&core);
    follows_pipewire_away_and_back(&mut pw, &core);

    thread::sleep(QUIET_AFTER_LAST_CHECK);
    sent_only_reads(&sent);
}

fn last_wpctl(bin: &Path) -> String {
    common::calls(bin).last().cloned().unwrap_or_default()
}

fn sink_level(core: &Core) -> (f64, bool) {
    let sink = &audio(core)["sink"];
    (
        sink["volume"].as_f64().unwrap(),
        sink["muted"].as_bool().unwrap(),
    )
}

fn a_set_shows_until_its_echo_is_overdue(core: &Core, ui: &mut Client, bin: &Path, sink: u64) {
    ui.call("audio.set", json!({"kind": "sink", "volume": 0.4}))
        .unwrap()
        .unwrap();
    assert_eq!(last_wpctl(bin), format!("wpctl set-volume {sink} 0.4"));
    assert_eq!(sink_level(core), (0.4, false));
}

fn the_volume_key_steps_from_the_shown_level(ui: &mut Client, bin: &Path, sink: u64, before: f64) {
    ui.call("osd.volume", json!({"step": "up"}))
        .unwrap()
        .unwrap();
    let after = before + 0.05;
    assert_eq!(last_wpctl(bin), format!("wpctl set-volume {sink} {after}"));
    let popup = common::until(ui, LONG_WAIT, |m| {
        matches!(m, mars_core_proto::FromCore::Ev { .. })
    });
    let mars_core_proto::FromCore::Ev { data, .. } = popup else {
        unreachable!()
    };
    assert_eq!(
        data.into_owned(),
        json!({"kind": "level", "icon": "speaker", "value": after, "before": before, "muted": false,
               "push": 0, "number": true, "control": "volume"})
    );
}

fn mute_default_and_per_node(core: &Core, ui: &mut Client, bin: &Path, sink: u64) {
    ui.call("audio.toggle_mute", json!({"kind": "sink"}))
        .unwrap()
        .unwrap();
    assert_eq!(last_wpctl(bin), format!("wpctl set-mute {sink} 1"));
    assert!(sink_level(core).1);
    let other = rows(core, "audio.sinks")[1]["node"].as_u64().unwrap();
    ui.call("audio.default", json!({"kind": "sink", "name": "t_sink_b"}))
        .unwrap()
        .unwrap();
    assert_eq!(last_wpctl(bin), format!("wpctl set-default {other}"));
    ui.call("audio.set", json!({"node": other, "mute": false}))
        .unwrap()
        .unwrap();
    assert_eq!(last_wpctl(bin), format!("wpctl set-mute {other} 0"));
    let no_input = ui
        .call("audio.nudge", json!({"kind": "source", "by": 0.1}))
        .unwrap()
        .unwrap_err();
    assert_eq!(no_input.code, "not_found");
}

#[test]
fn writes_go_through_wpctl_and_show_before_their_echo() {
    if !(have("pipewire") && have("pw-cli") && have("pw-metadata")) {
        eprintln!("skipped: pipewire, pw-cli or pw-metadata isn't installed");
        return;
    }
    let base = env::temp_dir().join(format!("mars-pw-act-{}", std::process::id()));
    let pw = PipeWire::start(&base.join("pw"));
    let bin = base.join("bin");
    fs::create_dir_all(&bin).unwrap();
    common::logging_script(&bin, "wpctl", "");
    let core = Core::start_with(
        &["--modules", "audio,osd"],
        &[
            ("PIPEWIRE_RUNTIME_DIR", base.join("pw").to_str().unwrap()),
            ("PIPEWIRE_REMOTE", ""),
            ("PATH", bin.to_str().unwrap()),
        ],
    );
    eventually(LONG_WAIT, || audio(&core)["ready"] == true);
    let sink = rows(&core, "audio.sinks")[0]["node"].as_u64().unwrap();
    set_default_sink(&pw, "t_sink_a");
    eventually(LONG_WAIT, || audio(&core)["sink"]["node"] == sink);
    set_props(&pw, sink, "{ channelVolumes: [ 0.125, 0.125 ] }");
    eventually(LONG_WAIT, || (sink_level(&core).0 - 0.5).abs() < 1e-9);
    let set_before = sink_level(&core).0;
    let mut ui = core.client(Role::Ui);
    ui.sub(&["osd"]).unwrap().unwrap();
    a_set_shows_until_its_echo_is_overdue(&core, &mut ui, &bin, sink);
    eventually(LONG_WAIT, || sink_level(&core) == (set_before, false));
    the_volume_key_steps_from_the_shown_level(&mut ui, &bin, sink, set_before);
    mute_default_and_per_node(&core, &mut ui, &bin, sink);
    drop(core);
    drop(pw);
    fs::remove_dir_all(&base).ok();
}

#[test]
fn an_app_balanced_fully_right_keeps_its_volume() {
    if !(have("pipewire") && have("pw-cli")) {
        eprintln!("skipped: pipewire or pw-cli isn't installed");
        return;
    }
    let base = env::temp_dir().join(format!("mars-pw-pan-{}", std::process::id()));
    let pw = PipeWire::start(&base.join("pw"));
    let bin = base.join("bin");
    fs::create_dir_all(&bin).unwrap();
    common::logging_script(&bin, "pw-cli", "");
    let core = Core::start_with(
        &["--modules", "audio"],
        &[
            ("PIPEWIRE_RUNTIME_DIR", base.join("pw").to_str().unwrap()),
            ("PIPEWIRE_REMOTE", ""),
            ("PATH", bin.to_str().unwrap()),
        ],
    );
    eventually(LONG_WAIT, || rows(&core, "audio.streams").len() == 1);
    let app = rows(&core, "audio.streams")[0]["node"].as_u64().unwrap();
    eventually(LONG_WAIT, || {
        set_props(&pw, app, "{ channelVolumes: [ 0, 1 ] }");
        rows(&core, "audio.streams")[0]["balance"] == json!(1.0)
    });
    assert_eq!(rows(&core, "audio.streams")[0]["volume"], json!(1.0));

    let mut ui = core.client(Role::Ui);
    let asked_for = |channels: &str| {
        format!("pw-cli set-param {app} Props {{ channelVolumes: [ {channels} ] }}")
    };
    ui.call("audio.balance", json!({"node": app, "balance": 0}))
        .unwrap()
        .unwrap();
    assert_eq!(last_call(&bin), asked_for("1, 1"));
    ui.call("audio.set", json!({"node": app, "volume": 0.5}))
        .unwrap()
        .unwrap();
    assert_eq!(last_call(&bin), asked_for("0, 0.125"));
    drop(core);
    drop(pw);
    fs::remove_dir_all(&base).ok();
}

fn effects(core: &Core) -> Value {
    snap(&core.socket(), "audio.effects")
}

fn last_call(bin: &Path) -> String {
    common::calls(bin).last().cloned().unwrap_or_default()
}

const CHAIN_SLOTS: [&str; 2] = ["output-a", "output-b"];

fn chain_text(sound: &Path) -> Option<String> {
    let newest = CHAIN_SLOTS
        .iter()
        .map(|slot| sound.join(format!("{slot}.conf")))
        .filter_map(|path| Some((fs::metadata(&path).ok()?.modified().ok()?, path)))
        .max()?;
    fs::read_to_string(newest.1).ok()
}

fn last_chain_call(bin: &Path, verb: &str) -> bool {
    let call = last_call(bin);
    CHAIN_SLOTS
        .iter()
        .any(|slot| call == format!("systemctl --user {verb} mars-sound-chain@{slot}.service"))
}

fn a_preset_writes_the_chain_and_restarts_it(
    core: &Core,
    ui: &mut Client,
    bin: &Path,
    sound: &Path,
) {
    ui.call(
        "audio.effects.preset",
        json!({"device": "t_sink_a", "name": "warm"}),
    )
    .unwrap()
    .unwrap();
    assert!(last_chain_call(bin, "restart"), "{}", last_call(bin));
    let text = chain_text(sound).unwrap();
    assert!(
        text.contains("filter.smart.target = { node.name = \"t_sink_a\" }"),
        "{text}"
    );
    let shown = effects(core);
    assert_eq!(shown["running"], "t_sink_a");
    assert_eq!(shown["devices"]["t_sink_a"]["preset"], "warm");
    assert_eq!(shown["devices"]["t_sink_a"]["edited"], false);
    assert_eq!(shown["devices"]["t_sink_b"]["rack"], json!([]));
}

fn an_edit_is_saved_and_reaches_the_chain(
    core: &Core,
    ui: &mut Client,
    sound: &Path,
    saved: &Path,
) {
    ui.call(
        "audio.effects.set",
        json!({"device": "t_sink_a", "path": "/2/bands/1/gain", "value": 4}),
    )
    .unwrap()
    .unwrap();
    assert!(chain_text(sound).unwrap().contains("\"Gain\" = 4 "));
    assert_eq!(effects(core)["devices"]["t_sink_a"]["edited"], true);
    let kept: Value = serde_json::from_slice(&fs::read(saved).unwrap()).unwrap();
    assert_eq!(
        kept["devices"]["t_sink_a"]["rack"][2]["bands"][1]["gain"],
        4.0
    );
    let refused = ui
        .call(
            "audio.effects.set",
            json!({"device": "t_sink_a", "path": "/9/gain", "value": 1}),
        )
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "bad_request");
}

fn dropped_edits_come_back_until_the_next_change(core: &Core, ui: &mut Client) {
    let mut done = |verb: &str, args: Value| {
        ui.call(verb, args).unwrap().unwrap();
        effects(core)
    };
    let warm = json!({"device": "t_sink_a", "name": "warm"});
    done("audio.effects.preset", warm);
    let fourth_band = json!({"device": "t_sink_a", "path": "/2/bands/1/gain", "value": 4});
    let edited = done("audio.effects.set", fourth_band)["devices"]["t_sink_a"].clone();
    assert_eq!(edited["edited"], true);
    let clear = json!({"device": "t_sink_a", "name": "clear"});
    assert_eq!(
        done("audio.effects.preset", clear.clone())["undoable"],
        true
    );
    let back = done("audio.effects.undo", json!({}));
    assert_eq!(back["devices"]["t_sink_a"], edited);
    done("audio.effects.preset", clear);
    let quieter = json!({"device": "t_sink_a", "path": "/0/on", "value": false});
    assert_eq!(done("audio.effects.set", quieter)["undoable"], false);
}

fn own_presets_and_output_settings(core: &Core, ui: &mut Client) {
    let speaker = json!({"device": "t_sink_a"});
    let with = |extra: Value| {
        let mut args = speaker.clone();
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        args
    };
    ui.call("audio.effects.save", with(json!({"name": "Desk"})))
        .unwrap()
        .unwrap();
    let shown = effects(core);
    assert_eq!(shown["own_presets"], json!(["Desk"]));
    assert_eq!(shown["devices"]["t_sink_a"]["preset"], "Desk");
    assert_eq!(shown["devices"]["t_sink_a"]["edited"], false);
    let refused = ui
        .call("audio.effects.save", with(json!({"name": "warm"})))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "exists");
    ui.call(
        "audio.effects.output",
        with(json!({"balance": -2, "loud": true})),
    )
    .unwrap()
    .unwrap();
    let device = &effects(core)["devices"]["t_sink_a"];
    assert_eq!(
        (device["balance"].as_f64(), device["loud"].as_bool()),
        (Some(-1.0), Some(true))
    );
    ui.call("audio.effects.output", with(json!({"balance": 0})))
        .unwrap()
        .unwrap();
    ui.call(
        "audio.effects.rename",
        json!({"name": "Desk", "to": "Loft"}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(effects(core)["devices"]["t_sink_a"]["preset"], "Loft");
    ui.call("audio.effects.forget", json!({"name": "Loft"}))
        .unwrap()
        .unwrap();
    let forgotten = effects(core);
    assert_eq!(forgotten["own_presets"], json!([]));
    assert_eq!(forgotten["devices"]["t_sink_a"]["preset"], Value::Null);
    assert_eq!(forgotten["devices"]["t_sink_a"]["edited"], true);
    assert_eq!(forgotten["undoable"], true);
    ui.call("audio.effects.undo", json!({})).unwrap().unwrap();
    let back = effects(core);
    assert_eq!(back["own_presets"], json!(["Loft"]));
    assert_eq!(back["devices"]["t_sink_a"]["preset"], "Loft");
    assert_eq!(back["undoable"], false);
}

fn the_chain_follows_the_default_output(pw: &PipeWire, core: &Core, bin: &Path, sound: &Path) {
    set_default_sink(pw, "t_sink_b");
    eventually(LONG_WAIT, || effects(core)["running"].is_null());
    assert!(
        !last_chain_call(bin, "stop"),
        "a chain stopped the moment it was switched off pauses the players"
    );
    eventually(LONG_WAIT, || last_chain_call(bin, "stop"));
    assert!(chain_text(sound).is_none());
    set_default_sink(pw, "t_sink_a");
    eventually(LONG_WAIT, || effects(core)["running"] == "t_sink_a");
    assert!(last_chain_call(bin, "restart"), "{}", last_call(bin));
}

#[test]
fn effects_run_only_for_the_default_output_and_only_when_on() {
    if !(have("pipewire") && have("pw-metadata")) {
        eprintln!("skipped: pipewire or pw-metadata isn't installed");
        return;
    }
    if !Path::new("/usr/lib/ladspa/sc4_1882.so").exists() {
        eprintln!("skipped: swh-plugins isn't installed");
        return;
    }
    let base = env::temp_dir().join(format!("mars-pw-effects-{}", std::process::id()));
    let pw = PipeWire::start(&base.join("pw"));
    let bin = base.join("bin");
    fs::create_dir_all(&bin).unwrap();
    for tool in ["wpctl", "systemctl", "pw-cli"] {
        common::logging_script(&bin, tool, "");
    }
    let core = Core::start_with(
        &["--modules", "audio"],
        &[
            ("PIPEWIRE_RUNTIME_DIR", base.join("pw").to_str().unwrap()),
            ("PIPEWIRE_REMOTE", ""),
            ("PATH", bin.to_str().unwrap()),
        ],
    );
    set_default_sink(&pw, "t_sink_a");
    eventually(LONG_WAIT, || {
        effects(&core)["devices"]["t_sink_a"].is_object()
    });
    assert!(
        common::calls(&bin).is_empty(),
        "nothing runs with no effects on"
    );
    let sound = core.dir.join("state/mars/sound");
    let saved = sound.join("tuning.json");
    let mut ui = core.client(Role::Ui);
    a_preset_writes_the_chain_and_restarts_it(&core, &mut ui, &bin, &sound);
    an_edit_is_saved_and_reaches_the_chain(&core, &mut ui, &sound, &saved);
    own_presets_and_output_settings(&core, &mut ui);
    the_chain_follows_the_default_output(&pw, &core, &bin, &sound);
    ui.call(
        "audio.effects.preset",
        json!({"device": "t_sink_a", "name": "flat"}),
    )
    .unwrap()
    .unwrap();
    eventually(LONG_WAIT, || last_chain_call(&bin, "stop"));
    assert!(chain_text(&sound).is_none());
    dropped_edits_come_back_until_the_next_change(&core, &mut ui);
    drop(core);
    drop(pw);
    fs::remove_dir_all(&base).ok();
}

fn same_sound(ui: &mut Client, on: bool) {
    ui.call("accessibility.set", json!({"same_sound": on}))
        .unwrap()
        .unwrap();
}

fn a_restarted_core_goes_on_with_the_chain_that_runs(core: &mut Core, bin: &Path, sound: &Path) {
    let running = effects(core)["running"].clone();
    let before_restart = chain_text(sound);
    let calls_before = common::calls(bin).len();
    core.restart();
    eventually(LONG_WAIT, || effects(core)["running"] == running);
    assert_eq!(chain_text(sound), before_restart);
    let since = common::calls(bin).split_off(calls_before);
    assert!(
        since.iter().any(|call| call.contains(" start ")),
        "{since:?}"
    );
    assert!(
        !since.iter().any(|call| call.contains(" restart ")),
        "{since:?}"
    );
}

#[test]
fn the_same_sound_in_both_ears_is_a_chain_of_its_own_that_follows_the_default_output() {
    if !(have("pipewire") && have("pw-metadata")) {
        eprintln!("skipped: pipewire or pw-metadata isn't installed");
        return;
    }
    let base = env::temp_dir().join(format!("mars-pw-same-{}", std::process::id()));
    let mut pw = PipeWire::start(&base.join("pw"));
    let bin = base.join("bin");
    fs::create_dir_all(&bin).unwrap();
    for tool in ["wpctl", "systemctl", "pw-cli"] {
        common::logging_script(&bin, tool, "");
    }
    let mut core = Core::start_with(
        &["--modules", "accessibility,audio"],
        &[
            ("PIPEWIRE_RUNTIME_DIR", base.join("pw").to_str().unwrap()),
            ("PIPEWIRE_REMOTE", ""),
            ("PATH", bin.to_str().unwrap()),
        ],
    );
    set_default_sink(&pw, "t_sink_a");
    eventually(LONG_WAIT, || {
        effects(&core)["devices"]["t_sink_a"].is_object()
    });
    assert!(common::calls(&bin).is_empty(), "off starts nothing");
    let sound = core.dir.join("state/mars/sound");
    let chain_on = |device: &str| {
        chain_text(&sound).is_some_and(|text| text.contains("same_l") && text.contains(device))
    };

    same_sound(&mut core.client(Role::Ui), true);
    eventually(LONG_WAIT, || chain_on("t_sink_a"));
    set_default_sink(&pw, "t_sink_b");
    eventually(LONG_WAIT, || effects(&core)["running"] == "t_sink_b");
    assert!(chain_on("t_sink_b"));

    a_restarted_core_goes_on_with_the_chain_that_runs(&mut core, &bin, &sound);

    let settings = core.dir.join("home/.config/mars/settings.toml");
    fs::write(&settings, "[accessibility]\nsame_sound = tru").unwrap();
    pw.stop();
    eventually(LONG_WAIT, || audio(&core)["ready"] == false);
    pw.spawn();
    eventually(LONG_WAIT, || audio(&core)["ready"] == true);
    set_default_sink(&pw, "t_sink_a");
    eventually(LONG_WAIT, || chain_on("t_sink_a"));
    fs::write(&settings, "[accessibility]\nsame_sound = true\n").unwrap();

    same_sound(&mut core.client(Role::Ui), false);
    eventually(LONG_WAIT, || chain_text(&sound).is_none());
    drop(core);
    drop(pw);
    fs::remove_dir_all(&base).ok();
}
