use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use mars_core_proto::{Kind, Role};
use mars_ext::wire::{FromExtension, ToExtension};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time;
use tokio::time::Instant;

use super::installs::{ids_missing_from, restart_reason, store_busy};
use super::link::{self, Link, retry_pause};
use super::manifest::{self, Layer, Manifest, ManifestError, Wake};
use super::off_list::OffList;
use super::offers::{self, Offers};
use super::own_devices::{self, DEVICE_GONE_GRACE, OwnDevices};
use super::row_status::{Reporter, RowStatuses};
use super::topic;
use crate::hooks::Hooks;
use crate::hub::{Hub, write_loop};
use crate::mailbox::{Caller, Cmd, CmdError, Mailbox, Reply};
use crate::module::{BoxFuture, Ctx, Host, Module};
use crate::modules::bar::{At, Run, Spot};
use crate::options::{Options, Profile};
use crate::util::offered_record::OfferedRecord;

mod rows;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mars-core-ext-{}-{name}", std::process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn install(folder: &Path, id: &str, text: &str) {
    let dir = folder.join(id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(manifest::FILE), text).unwrap();
}

const CLAUDE: &str = r#"
name = "Claude"
wake = "triggers"
commands = ["jump", "mark_seen"]

[[trigger]]
path = "/tmp/sessions"

[topics]
sessions = "list"
summary = "state"

[uses]
commands = ["windows.focus"]
"#;

#[test]
fn a_manifest_names_its_topics_commands_and_what_it_uses() {
    let folder = scratch("whole");
    install(&folder, "claude", CLAUDE);
    let installed = manifest::read_installed(&folder);
    let [claude] = installed.as_slice() else {
        panic!("one extension: {installed:?}");
    };
    assert_eq!(claude.name, "Claude");
    assert_eq!(claude.wake, Wake::Triggers);
    assert_eq!(claude.triggers, [PathBuf::from("/tmp/sessions")]);
    assert_eq!(claude.topics.get("sessions"), Some(&Kind::List));
    assert_eq!(claude.topics.get("summary"), Some(&Kind::State));
    assert_eq!(claude.topic("sessions"), "ext.claude.sessions");
    assert!(claude.commands.contains("jump"));
    assert!(claude.uses.contains("windows.focus"));
}

#[test]
fn a_broken_manifest_leaves_only_its_own_extension_out() {
    let folder = scratch("broken");
    install(&folder, "claude", CLAUDE);
    install(&folder, "weather", "wake = \"sometimes\"\n");
    install(&folder, "Bad_Id", "wake = \"while-on\"\n");
    let ids: Vec<String> = manifest::read_installed(&folder)
        .into_iter()
        .map(|manifest| manifest.id)
        .collect();
    assert_eq!(ids, ["claude"]);
}

static NEXT_REFUSAL: AtomicUsize = AtomicUsize::new(0);

fn refusal(text: &str) -> String {
    let folder = scratch(&format!(
        "refusal-{}",
        NEXT_REFUSAL.fetch_add(1, Ordering::Relaxed)
    ));
    install(&folder, "probe", text);
    match manifest::read(&folder.join("probe").join(manifest::FILE), "probe") {
        Err(ManifestError::Invalid { why, .. }) => why,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn an_extension_may_not_use_another_extensions_commands_or_bare_names() {
    let other = refusal("wake = \"while-on\"\n[uses]\ncommands = [\"ext.weather.refresh\"]\n");
    assert!(other.contains("ext.weather.refresh"), "{other}");
    let bare = refusal("wake = \"while-on\"\n[uses]\ncommands = [\"focus\"]\n");
    assert!(bare.contains("focus"), "{bare}");
}

#[test]
fn waking_on_triggers_needs_a_trigger_and_topics_are_state_or_list() {
    assert!(refusal("wake = \"triggers\"\n").contains("names none"));
    let stream = refusal("wake = \"while-on\"\n[topics]\nlevel = \"stream\"\n");
    assert!(stream.contains("level"), "{stream}");
    let relative = refusal("wake = \"triggers\"\n[[trigger]]\npath = \"sessions\"\n");
    assert!(relative.contains("sessions"), "{relative}");
}

#[test]
fn a_trigger_under_home_is_found_there() {
    let folder = scratch("home");
    install(
        &folder,
        "claude",
        "wake = \"triggers\"\n[[trigger]]\npath = \"~/.claude/sessions\"\n",
    );
    let installed = manifest::read_installed(&folder);
    let home = crate::util::xdg::home();
    assert_eq!(installed[0].triggers, [home.join(".claude/sessions")]);
}

const PARTS: &str = r#"
wake = "while-on"

[[ui]]
name = "item"
file = "NotesItem.qml"
layer = "bar"
run = "end"

[[ui]]
name = "panel"
file = "Notes.qml"
layer = "panel"

[[ui]]
name = "popup"
file = "Popup.qml"
layer = "card"
"#;

#[test]
fn ui_parts_are_files_beside_the_manifest_on_their_layers() {
    let folder = scratch("files");
    install(&folder, "notes", PARTS);
    let installed = manifest::read_installed(&folder);
    let notes = &installed[0];
    let layers: Vec<(&str, Layer)> = notes
        .parts
        .iter()
        .map(|part| (part.name.as_str(), part.layer))
        .collect();
    assert_eq!(
        layers,
        [
            (
                "item",
                Layer::Bar(Spot {
                    run: Run::End,
                    at: At::Last
                })
            ),
            ("panel", Layer::Panel),
            ("popup", Layer::Card)
        ]
    );
    assert_eq!(notes.parts[1].file, folder.join("notes/Notes.qml"));
    assert_eq!(
        notes.bar(),
        Some(Spot {
            run: Run::End,
            at: At::Last
        })
    );
    let surfaces: Vec<String> = notes
        .parts
        .iter()
        .map(|part| notes.part_surface(part))
        .collect();
    assert_eq!(
        surfaces,
        ["ext.notes", "ext.notes.panel", "ext.notes.popup"]
    );
}

#[test]
fn a_ui_part_that_is_unclear_or_outside_the_manifests_folder_is_refused() {
    for (part, field) in [
        (
            "name = \"item\"\nfile = \"../Other.qml\"\nlayer = \"panel\"",
            "file",
        ),
        (
            "name = \"item\"\nfile = \"Item.js\"\nlayer = \"panel\"",
            "file",
        ),
        (
            "name = \"item\"\nfile = \"Item.qml\"\nlayer = \"bar\"\nrun = \"middle\"",
            "run",
        ),
        (
            "name = \"item\"\nfile = \"Item.qml\"\nlayer = \"bar\"\nat = \"sideways\"",
            "at",
        ),
        (
            "name = \"item\"\nfile = \"Item.qml\"\nlayer = \"desk\"",
            "layer",
        ),
        (
            "name = \"Item\"\nfile = \"Item.qml\"\nlayer = \"panel\"",
            "name",
        ),
        ("file = \"/usr/share/Panel.qml\"\nlayer = \"panel\"", "name"),
    ] {
        let why = refusal(&format!("wake = \"while-on\"\n[[ui]]\n{part}\n"));
        assert!(why.contains(field), "{part}: {why}");
    }
}

#[test]
fn an_extension_has_one_bar_item_and_parts_of_distinct_names() {
    let two_bars = "[[ui]]\nname = \"a\"\nfile = \"A.qml\"\nlayer = \"bar\"\nrun = \"end\"\n";
    let why = refusal(&format!(
        "wake = \"while-on\"\n{two_bars}{}",
        two_bars.replace("\"a\"", "\"b\"")
    ));
    assert!(why.contains("bar"), "{why}");
    let twice = "[[ui]]\nname = \"a\"\nfile = \"A.qml\"\nlayer = \"panel\"\n";
    let why = refusal(&format!("wake = \"while-on\"\n{twice}{twice}"));
    assert!(why.contains("two"), "{why}");
}

#[test]
fn a_hook_is_one_core_has_and_names_what_it_is_narrowed_to() {
    let folder = scratch("hooks");
    install(
        &folder,
        "notes",
        "wake = \"while-on\"\n[hooks]\n\"notify.incoming\" = { apps = [\"code\"] }\n",
    );
    let installed = manifest::read_installed(&folder);
    assert_eq!(
        installed[0].hooks["notify.incoming"]["apps"],
        ["code".to_string()]
    );
    for (hooks, why_has) in [
        ("\"notify.outgoing\" = { apps = [\"code\"] }", "no hook"),
        ("\"notify.incoming\" = {}", "apps"),
        ("\"notify.incoming\" = { apps = [] }", "at least one"),
        (
            "\"notify.incoming\" = { apps = [\"code\"], urgency = [\"low\"] }",
            "urgency",
        ),
    ] {
        let why = refusal(&format!("wake = \"while-on\"\n[hooks]\n{hooks}\n"));
        assert!(why.contains(why_has), "{hooks}: {why}");
    }
    let asleep = refusal(
        "wake = \"triggers\"\n[[trigger]]\npath = \"/tmp/notes\"\n[hooks]\n\"notify.incoming\" = { apps = [\"code\"] }\n",
    );
    assert!(asleep.contains("while-on"), "{asleep}");
}

#[test]
fn an_extension_follows_core_topics_but_not_extensions() {
    let folder = scratch("follows");
    install(
        &folder,
        "notes",
        "wake = \"while-on\"\n[uses]\ntopics = [\"focus\", \"power.battery\"]\n",
    );
    let installed = manifest::read_installed(&folder);
    assert!(installed[0].follows.contains("power.battery"));
    for topic in ["ext", "ext.other.items"] {
        let why = refusal(&format!(
            "wake = \"while-on\"\n[uses]\ntopics = [\"{topic}\"]\n"
        ));
        assert!(why.contains("follow"), "{topic}: {why}");
    }
}

#[test]
fn a_manifests_tables_may_be_written_inline() {
    let folder = scratch("inline");
    install(
        &folder,
        "notes",
        r#"
wake = "triggers"
trigger = [{ path = "/tmp/notes" }]
topics = { pages = "list" }
uses = { commands = ["windows.focus"] }
ui = [{ name = "item", file = "NotesItem.qml", layer = "bar", run = "start" }]
"#,
    );
    let installed = manifest::read_installed(&folder);
    let [notes] = installed.as_slice() else {
        panic!("one extension: {installed:?}");
    };
    assert_eq!(notes.triggers, [PathBuf::from("/tmp/notes")]);
    assert_eq!(notes.topics.get("pages"), Some(&Kind::List));
    assert!(notes.uses.contains("windows.focus"));
    assert_eq!(
        notes.bar(),
        Some(Spot {
            run: Run::Start,
            at: At::Last
        })
    );
}

#[test]
fn a_trigger_that_isnt_a_table_is_refused() {
    let why = refusal("wake = \"triggers\"\ntrigger = [\"/tmp/notes\"]\n");
    assert!(why.contains("trigger"), "{why}");
}

#[test]
fn a_failing_extension_waits_longer_each_time_up_to_five_minutes() {
    assert_eq!(retry_pause(0), Duration::ZERO);
    assert_eq!(retry_pause(1), Duration::from_secs(1));
    assert_eq!(retry_pause(2), Duration::from_secs(5));
    assert_eq!(retry_pause(5), Duration::from_mins(5));
    assert_eq!(retry_pause(50), Duration::from_mins(5));
}

#[test]
fn a_summary_is_optional_text() {
    let folder = scratch("summary");
    install(
        &folder,
        "notes",
        "summary = \"Jot things down\"\nwake = \"while-on\"\n",
    );
    install(&folder, "bare", "wake = \"while-on\"\n");
    let installed = manifest::read_installed(&folder);
    let summaries: Vec<(&str, &str)> = installed
        .iter()
        .map(|manifest| (manifest.id.as_str(), manifest.summary.as_str()))
        .collect();
    assert_eq!(summaries, [("bare", ""), ("notes", "Jot things down")]);
    let why = refusal("summary = 3\nwake = \"while-on\"\n");
    assert!(why.contains("summary"), "{why}");
}

#[test]
fn the_topic_says_whether_each_extension_is_on_and_what_it_uses() {
    let folder = scratch("topic");
    install(
        &folder,
        "notes",
        r#"
name = "Notes"
summary = "Jot things down"
line = "Your notes, in the bar"
wake = "while-on"

[uses]
commands = ["power.inhibit"]
topics = ["hypr.clients"]

[hooks]
"notify.incoming" = { apps = ["code"] }

[[ui]]
name = "panel"
file = "Notes.qml"
layer = "panel"
"#,
    );
    let installed = installed_in(&folder);
    let mut off = OffList::default();
    off.set("notes", false);
    let shown = topic::shown(&installed, &off);
    assert_eq!(
        shown,
        json!({"installed": [{
            "id": "notes",
            "surface": "ext.notes",
            "name": "Notes",
            "summary": "Jot things down",
            "line": "Your notes, in the bar",
            "devices": "",
            "on": false,
            "unit": "mars-ext@notes.service",
            "slice": "app-mars\\x2dextensions-notes.slice",
            "package": "mars-ext-notes",
            "parts": [{
                "name": "panel",
                "surface": "ext.notes.panel",
                "file": folder.join("notes/Notes.qml"),
                "layer": "panel",
            }],
            "uses": {
                "topics": ["hypr.clients"],
                "commands": ["power.inhibit"],
                "hooks": [{"point": "notify.incoming", "apps": ["code"]}],
            },
        }]})
    );
    off.set("notes", true);
    assert_eq!(topic::shown(&installed, &off)["installed"][0]["on"], true);
}

#[test]
fn the_off_list_is_kept_beside_other_tables() {
    let folder = scratch("off");
    let settings = folder.join("settings.toml");
    fs::write(&settings, "[features]\noff = [\"dictation\"]\n").unwrap();
    let mut off = OffList::read(&settings);
    assert!(!off.is_off("notes"));
    off.set("notes", false);
    off.write(&settings).unwrap();
    let text = fs::read_to_string(&settings).unwrap();
    assert!(text.contains("dictation"), "{text}");
    assert!(OffList::read(&settings).is_off("notes"));
}

#[test]
fn core_restarts_only_when_the_installed_extensions_differ() {
    let folder = scratch("installs");
    install(&folder, "claude", CLAUDE);
    install(&folder, "notes", PARTS);
    let before = manifest::read_installed(&folder);
    assert_eq!(restart_reason(&before, &before), None);
    fs::remove_dir_all(folder.join("notes")).unwrap();
    install(&folder, "weather", "wake = \"while-on\"\n");
    let after = manifest::read_installed(&folder);
    let why = restart_reason(&before, &after).unwrap();
    assert!(why.contains("installed: weather"), "{why}");
    assert!(why.contains("removed: notes"), "{why}");
    assert_eq!(ids_missing_from(&before, &after), ["notes"]);
    install(&folder, "claude", &CLAUDE.replace("Claude", "Claude Code"));
    let changed = restart_reason(&after, &manifest::read_installed(&folder)).unwrap();
    assert!(changed.contains("changed: claude"), "{changed}");
}

#[test]
fn a_store_job_holds_the_restart_until_it_ends_or_its_backend_is_gone() {
    let ready = json!({"backend": "ready"});
    let running = json!({"id": "1", "stage": "remove", "ended": null});
    assert!(store_busy(Some(&ready), Some(&running)));
    assert!(!store_busy(Some(&ready), Some(&json!({}))));
    assert!(!store_busy(
        Some(&ready),
        Some(&json!({"id": "1", "stage": "done", "ended": 1_700_000_000}))
    ));
    assert!(!store_busy(
        Some(&json!({"backend": "failed"})),
        Some(&running)
    ));
    assert!(!store_busy(None, Some(&running)));
}

#[test]
fn unit_names_escape_an_ids_dashes_as_systemd_escape_does() {
    assert_eq!(link::unit_instance("claude2"), "claude2");
    assert_eq!(link::unit_instance("my-notes"), "my\\x2dnotes");
    assert_eq!(link::service_unit("a--b"), "mars-ext@a\\x2d\\x2db.service");
    assert_eq!(link::socket_unit("a-"), "mars-ext@a\\x2d.socket");
    assert_eq!(
        link::slice("my-notes"),
        "app-mars\\x2dextensions-my\\x2dnotes.slice"
    );
}

#[test]
fn an_extension_may_not_switch_features_or_extensions() {
    for command in ["activity.feature", "ext.switch", "ext.notes.jump"] {
        let why = refusal(&format!(
            "wake = \"while-on\"\n[uses]\ncommands = [\"{command}\"]\n"
        ));
        assert!(why.contains(command), "{command}: {why}");
    }
    let folder = scratch("allowed-uses");
    install(
        &folder,
        "notes",
        "wake = \"while-on\"\n[uses]\ncommands = [\"activity.quit\"]\n",
    );
    assert!(
        manifest::read_installed(&folder)[0]
            .uses
            .contains("activity.quit")
    );
}

#[test]
fn a_name_that_isnt_text_is_refused() {
    let why = refusal("name = 3\nwake = \"while-on\"\n");
    assert!(why.contains("name"), "{why}");
}

const BUDS: &str = r#"
name = "Galaxy Buds"
wake = "devices"
commands = ["set", "ring", "retry"]

[topics]
buds = "state"

[uses]
topics = ["bluetooth.devices"]

[[ui]]
name = "page"
file = "BudsPage.qml"
layer = "device"
"#;
const FIRST_BUDS: &str = "AA:00:00:00:00:01";
const SECOND_BUDS: &str = "AA:00:00:00:00:02";
const SPEAKER: &str = "BB:00:00:00:00:01";
const HEADPHONES: &str = "CC:00:00:00:00:01";
const MOUSE: &str = "DD:00:00:00:00:01";
const PROMPT: Duration = Duration::from_secs(5);
const BRIEFLY: Duration = Duration::from_millis(200);
const RECORD_CHECK: Duration = Duration::from_millis(10);

fn installed_in(folder: &Path) -> Vec<Arc<Manifest>> {
    manifest::read_installed(folder)
        .into_iter()
        .map(Arc::new)
        .collect()
}

#[test]
fn an_extension_waking_on_devices_may_bring_a_device_page_and_a_dashed_id() {
    let folder = scratch("devices");
    install(&folder, "galaxy-buds", BUDS);
    let installed = installed_in(&folder);
    let [buds] = installed.as_slice() else {
        panic!("one extension: {installed:?}");
    };
    assert_eq!(buds.wake, Wake::Devices);
    assert_eq!(buds.topic("buds"), "ext.galaxy-buds.buds");
    assert_eq!(buds.parts[0].layer, Layer::Device);
    assert_eq!(buds.bar(), None);
    let shown = topic::shown(&installed, &OffList::default());
    assert_eq!(
        shown["installed"][0]["parts"],
        json!([{
            "name": "page",
            "surface": "ext.galaxy-buds.page",
            "file": folder.join("galaxy-buds/BudsPage.qml"),
            "layer": "device",
        }])
    );
    assert_eq!(
        shown["installed"][0]["unit"],
        "mars-ext@galaxy\\x2dbuds.service"
    );
}

#[test]
fn waking_on_devices_needs_the_devices_topic_followed_and_no_hooks() {
    for uses in ["", "[uses]\ntopics = [\"bluetooth\"]\n"] {
        let why = refusal(&format!("wake = \"devices\"\n{uses}"));
        assert!(why.contains("bluetooth.devices"), "{uses}: {why}");
    }
    let hooked = refusal(
        "wake = \"devices\"\n[uses]\ntopics = [\"bluetooth.devices\"]\n[hooks]\n\"notify.incoming\" = { apps = [\"code\"] }\n",
    );
    assert!(hooked.contains("while-on"), "{hooked}");
}

#[test]
fn a_device_page_is_refused_unless_the_extension_wakes_on_devices() {
    let page = "[[ui]]\nname = \"page\"\nfile = \"Page.qml\"\nlayer = \"device\"\n";
    for wake in [
        "wake = \"while-on\"\n",
        "wake = \"triggers\"\n[[trigger]]\npath = \"/tmp/notes\"\n",
    ] {
        let why = refusal(&format!("{wake}{page}"));
        assert!(why.contains("device page"), "{wake}: {why}");
    }
}

struct Declared {
    id: &'static str,
    topics: Vec<(String, Kind)>,
}

impl Module for Declared {
    fn id(&self) -> &'static str {
        self.id
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        self.topics.clone()
    }

    fn run(&self, _ctx: Ctx) -> BoxFuture {
        Box::pin(std::future::pending())
    }
}

fn options() -> Options {
    Options {
        profile: Profile::Test,
        dir: PathBuf::new(),
        socket: PathBuf::new(),
        front: PathBuf::new(),
        pidfile: PathBuf::new(),
        observe: false,
        allow: BTreeSet::new(),
        modules: None,
        die_with_parent: false,
        stall_check: Duration::from_secs(1),
    }
}

fn declared(hub: &Hub, id: &'static str, topics: Vec<(String, Kind)>) -> Arc<Mailbox> {
    let module: Arc<dyn Module> = Arc::new(Declared { id, topics });
    hub.declare_module(&module);
    hub.mailbox(id).unwrap()
}

fn hub_with_devices() -> Hub {
    let hub = Hub::new(&options());
    declared(
        &hub,
        "bluetooth",
        vec![(own_devices::TOPIC.to_string(), Kind::List)],
    );
    hub
}

fn answering(hub: &Hub, id: &'static str) -> mpsc::UnboundedReceiver<(String, Value)> {
    let mailbox = declared(hub, id, Vec::new());
    let (heard, asked) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        loop {
            let cmd = mailbox.recv().await;
            heard.send((cmd.verb.clone(), cmd.args.clone())).ok();
            cmd.reply.ok(json!({}));
        }
    });
    asked
}

async fn next_asked(asked: &mut mpsc::UnboundedReceiver<(String, Value)>) -> (String, Value) {
    time::timeout(PROMPT, asked.recv()).await.unwrap().unwrap()
}

fn device_row(address: &str, connected: bool, product: &str, extension: Option<&str>) -> Value {
    json!({
        "id": format!("/org/bluez/hci0/dev_{}", address.replace(':', "_")),
        "name": "Alice's Buds",
        "connected": connected,
        "paired": true,
        "address": address,
        "product": {"id": product, "name": product, "extension": extension},
    })
}

fn buds_row(address: &str, connected: bool) -> Value {
    device_row(address, connected, "Galaxy Buds3 Pro", Some("galaxy-buds"))
}

fn among_others(own: Vec<Value>) -> Vec<Value> {
    let mut rows = vec![
        device_row(SPEAKER, true, "Emberton II", Some("marshall")),
        device_row(MOUSE, true, "MX Master 3S", None),
        json!({"id": "/org/bluez/hci0/dev_EE", "connected": true, "address": "EE:00:00:00:00:01"}),
    ];
    rows.extend(own);
    rows
}

struct Linked {
    listener: UnixListener,
    commands: mpsc::Sender<Cmd>,
    link: JoinHandle<()>,
    news: watch::Receiver<RowStatuses>,
}

fn linked(hub: &Hub, folder: &Path, topics: Vec<(String, Kind)>) -> Linked {
    let host = Host {
        hub: hub.clone(),
        opts: Arc::new(options()),
    };
    let socket = folder.join("link.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let (sender, commands) = mpsc::channel(1);
    let (statuses, news) = watch::channel(RowStatuses::default());
    let manifest = installed_in(folder).remove(0);
    let link = Link {
        ctx: Ctx::new("ext", &host, declared(hub, "ext", topics)),
        hooks: Hooks::default(),
        reporter: Reporter::of(&manifest.id, &statuses),
        manifest,
        socket,
        commands,
        failures: 0,
    };
    Linked {
        listener,
        commands: sender,
        link: tokio::spawn(link.run()),
        news,
    }
}

impl Linked {
    async fn accepted(&self) -> UnixStream {
        let (stream, _) = time::timeout(PROMPT, self.listener.accept())
            .await
            .unwrap()
            .unwrap();
        stream
    }

    async fn refusal(&self, verb: &str) -> CmdError {
        let (reply, answer) = Reply::local();
        let cmd = Cmd {
            verb: verb.into(),
            args: json!({}),
            from: Caller::CORE,
            reply,
        };
        self.commands.send(cmd).await.ok().unwrap();
        time::timeout(PROMPT, answer)
            .await
            .unwrap()
            .unwrap()
            .unwrap_err()
    }

    async fn ended(self) {
        drop(self.commands);
        time::timeout(PROMPT, self.link).await.unwrap().unwrap();
    }
}

async fn devices_told(lines: &mut Lines<BufReader<UnixStream>>) -> Vec<Value> {
    loop {
        let line = time::timeout(PROMPT, lines.next_line())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        if let Some(ToExtension::Topic { topic, value }) = ToExtension::decode(line.as_bytes())
            && topic == own_devices::TOPIC
        {
            return value.as_array().unwrap().clone();
        }
    }
}

async fn hung_up_within(lines: &mut Lines<BufReader<UnixStream>>, limit: Duration) -> bool {
    let read_to_the_end = async { while let Ok(Some(_)) = lines.next_line().await {} };
    time::timeout(limit, read_to_the_end).await.is_ok()
}

async fn published_as(hub: &Hub, topic: &str, wanted: &Value) -> bool {
    let mut changes = hub.follow(&[topic]);
    let seen = async {
        while hub.published(topic).as_ref() != Some(wanted) {
            changes.changed_topics().await;
        }
    };
    time::timeout(PROMPT, seen).await.is_ok()
}

#[tokio::test(start_paused = true)]
async fn a_devices_extension_is_linked_while_a_device_of_its_own_is_connected() {
    let folder = scratch("device-link");
    install(&folder, "galaxy-buds", BUDS);
    let hub = hub_with_devices();
    let linked = linked(&hub, &folder, Vec::new());

    hub.set_list(own_devices::TOPIC, vec![buds_row(FIRST_BUDS, false)]);
    assert!(
        time::timeout(BRIEFLY, linked.listener.accept())
            .await
            .is_err()
    );
    let refused = linked.refusal("ext.galaxy-buds.set").await;
    assert_eq!(refused.code, "unavailable");

    let both = vec![buds_row(FIRST_BUDS, true), buds_row(SECOND_BUDS, true)];
    hub.set_list(own_devices::TOPIC, both.clone());
    let mut lines = BufReader::new(linked.accepted().await).lines();
    assert_eq!(devices_told(&mut lines).await, both);

    let one = vec![buds_row(FIRST_BUDS, false), buds_row(SECOND_BUDS, true)];
    hub.set_list(own_devices::TOPIC, one.clone());
    assert_eq!(devices_told(&mut lines).await, one);
    assert!(time::timeout(BRIEFLY, lines.next_line()).await.is_err());

    let none = vec![buds_row(FIRST_BUDS, false), buds_row(SECOND_BUDS, false)];
    hub.set_list(own_devices::TOPIC, none.clone());
    assert_eq!(devices_told(&mut lines).await, none);
    assert!(!hung_up_within(&mut lines, DEVICE_GONE_GRACE / 2).await);
    hub.set_list(own_devices::TOPIC, one.clone());
    assert_eq!(devices_told(&mut lines).await, one);
    assert!(!hung_up_within(&mut lines, DEVICE_GONE_GRACE * 2).await);

    hub.set_list(own_devices::TOPIC, none);
    assert!(hung_up_within(&mut lines, DEVICE_GONE_GRACE + PROMPT).await);

    hub.set_list(own_devices::TOPIC, vec![buds_row(FIRST_BUDS, true)]);
    let mut lines = BufReader::new(linked.accepted().await).lines();
    linked.ended().await;
    assert!(hung_up_within(&mut lines, PROMPT).await);
}

#[tokio::test(start_paused = true)]
async fn the_last_device_is_gone_once_it_has_stayed_away_for_the_grace() {
    let hub = hub_with_devices();
    hub.set_list(own_devices::TOPIC, vec![buds_row(FIRST_BUDS, true)]);
    let mut devices = OwnDevices::following(&hub, "galaxy-buds");
    let shortly_before = DEVICE_GONE_GRACE.saturating_sub(Duration::from_secs(1));
    let shortly_after = DEVICE_GONE_GRACE + Duration::from_secs(1);

    hub.set_list(own_devices::TOPIC, vec![buds_row(FIRST_BUDS, false)]);
    assert!(time::timeout(shortly_before, devices.gone()).await.is_err());
    hub.set_list(own_devices::TOPIC, vec![buds_row(FIRST_BUDS, true)]);
    assert!(
        time::timeout(DEVICE_GONE_GRACE * 2, devices.gone())
            .await
            .is_err()
    );

    hub.set_list(own_devices::TOPIC, vec![buds_row(FIRST_BUDS, false)]);
    let left = Instant::now();
    devices.gone().await;
    assert!((DEVICE_GONE_GRACE..shortly_after).contains(&left.elapsed()));
}

const BUDS_WHILE_ON: &str = r#"
name = "Galaxy Buds"
wake = "while-on"

[uses]
topics = ["bluetooth.devices"]
"#;

#[test]
fn a_device_on_a_cable_counts_as_connected() {
    let hub = hub_with_devices();
    let mut row = buds_row(FIRST_BUDS, false);
    row["wired"] = json!(true);
    hub.set_list(own_devices::TOPIC, vec![row]);
    assert_eq!(own_devices::connected_devices(&hub).len(), 1);
}

#[tokio::test]
async fn an_extension_is_told_only_the_devices_of_its_own_however_it_wakes() {
    for (name, manifest) in [
        ("device-own-rows", BUDS),
        ("while-on-own-rows", BUDS_WHILE_ON),
    ] {
        let folder = scratch(name);
        install(&folder, "galaxy-buds", manifest);
        let hub = hub_with_devices();
        let linked = linked(&hub, &folder, Vec::new());

        let own = vec![buds_row(FIRST_BUDS, true), buds_row(SECOND_BUDS, false)];
        hub.set_list(own_devices::TOPIC, among_others(own.clone()));
        let mut lines = BufReader::new(linked.accepted().await).lines();
        assert_eq!(devices_told(&mut lines).await, own, "{name}");

        let mut with_one_more = among_others(own);
        with_one_more.push(device_row(
            HEADPHONES,
            true,
            "WH-1000XM5",
            Some("sony-headphones"),
        ));
        hub.set_list(own_devices::TOPIC, with_one_more);
        let told_more = time::timeout(BRIEFLY, lines.next_line()).await;
        assert!(told_more.is_err(), "{name}");

        let both = vec![buds_row(FIRST_BUDS, true), buds_row(SECOND_BUDS, true)];
        hub.set_list(own_devices::TOPIC, among_others(both.clone()));
        assert_eq!(devices_told(&mut lines).await, both, "{name}");
        linked.ended().await;
    }
}

const BUDS_STATE: &str = "ext.galaxy-buds.buds";

async fn publish(program: &mut UnixStream, topic: &str, value: Value) {
    let published = FromExtension::Publish {
        topic: topic.into(),
        value,
    };
    program.write_all(&published.encode()).await.unwrap();
}

#[tokio::test]
async fn a_program_that_stops_with_its_device_gone_has_not_failed() {
    let folder = scratch("device-stop");
    install(&folder, "galaxy-buds", BUDS);
    let hub = hub_with_devices();
    let linked = linked(&hub, &folder, vec![(BUDS_STATE.to_string(), Kind::State)]);

    hub.set_list(own_devices::TOPIC, vec![buds_row(FIRST_BUDS, true)]);
    let mut program = linked.accepted().await;
    publish(&mut program, "buds", json!({"link": "ready"})).await;
    assert!(published_as(&hub, BUDS_STATE, &json!({"link": "ready"})).await);
    hub.set_list(own_devices::TOPIC, vec![buds_row(FIRST_BUDS, false)]);
    drop(program);
    assert!(published_as(&hub, BUDS_STATE, &json!({})).await);

    hub.set_list(own_devices::TOPIC, vec![buds_row(FIRST_BUDS, true)]);
    let started_again = time::timeout(BRIEFLY, linked.listener.accept()).await;
    assert!(started_again.is_ok());
    linked.ended().await;
}

const NOTES: &str = r#"
name = "Notes"
wake = "while-on"

[topics]
draft = "state"
pages = "list"
summary = "state"
"#;
const NOTES_DRAFT: &str = "ext.notes.draft";
const NOTES_PAGES: &str = "ext.notes.pages";
const NOTES_SUMMARY: &str = "ext.notes.summary";

#[tokio::test]
async fn what_an_extension_published_is_emptied_when_its_session_ends() {
    let folder = scratch("emptied");
    install(&folder, "notes", NOTES);
    let hub = Hub::new(&options());
    let topics = vec![
        (NOTES_DRAFT.to_string(), Kind::State),
        (NOTES_PAGES.to_string(), Kind::List),
        (NOTES_SUMMARY.to_string(), Kind::State),
    ];
    let linked = linked(&hub, &folder, topics);

    let mut program = linked.accepted().await;
    publish(&mut program, "pages", json!([{"id": "groceries"}])).await;
    publish(&mut program, "summary", json!({"count": 1})).await;
    assert!(published_as(&hub, NOTES_PAGES, &json!([{"id": "groceries"}])).await);
    assert!(published_as(&hub, NOTES_SUMMARY, &json!({"count": 1})).await);
    drop(program);
    assert!(published_as(&hub, NOTES_SUMMARY, &json!({})).await);
    assert!(published_as(&hub, NOTES_PAGES, &json!([])).await);
    assert_eq!(hub.published(NOTES_DRAFT), None);
    linked.ended().await;
}

async fn recorded(record: &Path, addresses: &[&str]) -> bool {
    let mut wanted = addresses.join("\n");
    wanted.push('\n');
    let written = async {
        while fs::read_to_string(record).unwrap_or_default() != wanted {
            time::sleep(RECORD_CHECK).await;
        }
    };
    time::timeout(PROMPT, written).await.is_ok()
}

#[tokio::test]
async fn a_connected_device_whose_extension_isnt_installed_is_offered_it_once_ever() {
    let record = scratch("offer-once").join("mars/bluetooth-extension-offered");
    let hub = hub_with_devices();
    let mut notes = answering(&hub, "notify");
    let offered = OfferedRecord::at(record.clone());
    let offering = tokio::spawn(Offers::new(&hub, &[], offered.clone()).run());

    hub.set_list(own_devices::TOPIC, vec![buds_row(FIRST_BUDS, true)]);
    let (verb, note) = next_asked(&mut notes).await;
    assert_eq!(verb, "notify.post");
    assert_eq!(
        note,
        json!({
            "app": "Bluetooth",
            "summary": "Controls for Galaxy Buds3 Pro",
            "body": "Get its extension to change its settings here.",
            "icon": "bluetooth-symbolic",
            "key": "mars-bluetooth-extension-galaxy-buds",
            "actions": [["default", "Get"], ["get", "Get"]],
            "answer_to": "ext.offer_answered",
        })
    );
    assert!(recorded(&record, &[FIRST_BUDS]).await);

    hub.set_list(own_devices::TOPIC, vec![buds_row(FIRST_BUDS, false)]);
    let speaker = device_row(SPEAKER, true, "Emberton II", Some("marshall"));
    let back_with_a_speaker = vec![buds_row(FIRST_BUDS, true), speaker.clone()];
    hub.set_list(own_devices::TOPIC, back_with_a_speaker);
    let (_, note) = next_asked(&mut notes).await;
    assert_eq!(note["summary"], "Controls for Emberton II");
    assert!(recorded(&record, &[FIRST_BUDS, SPEAKER]).await);
    offering.abort();

    let after_a_restart = tokio::spawn(Offers::new(&hub, &[], offered).run());
    let headphones = device_row(HEADPHONES, true, "WH-1000XM5", Some("sony-headphones"));
    let all = vec![buds_row(FIRST_BUDS, true), speaker, headphones];
    hub.set_list(own_devices::TOPIC, all);
    let (_, note) = next_asked(&mut notes).await;
    assert_eq!(note["summary"], "Controls for WH-1000XM5");
    assert!(time::timeout(BRIEFLY, notes.recv()).await.is_err());
    after_a_restart.abort();
}

#[tokio::test]
async fn only_a_connected_device_of_an_extension_that_isnt_installed_is_offered_it() {
    let folder = scratch("offer-installed");
    install(&folder, "galaxy-buds", BUDS);
    let record = folder.join("offered");
    let hub = hub_with_devices();
    let mut notes = answering(&hub, "notify");
    let offered = OfferedRecord::at(record.clone());
    let offering = tokio::spawn(Offers::new(&hub, &installed_in(&folder), offered).run());

    let rows = vec![
        buds_row(FIRST_BUDS, true),
        device_row(HEADPHONES, false, "WH-1000XM5", Some("sony-headphones")),
        device_row(MOUSE, true, "MX Master 3S", None),
        json!({"id": "/org/bluez/hci0/dev_EE", "connected": true, "address": "EE:00:00:00:00:01"}),
        device_row(SPEAKER, true, "Emberton II", Some("marshall")),
    ];
    hub.set_list(own_devices::TOPIC, rows);
    let (_, note) = next_asked(&mut notes).await;
    assert_eq!(note["summary"], "Controls for Emberton II");
    assert!(recorded(&record, &[SPEAKER]).await);
    assert!(time::timeout(BRIEFLY, notes.recv()).await.is_err());
    offering.abort();
}

fn ui_events(hub: &Hub) -> Lines<BufReader<UnixStream>> {
    hub.declare_core_topics();
    let (ui, outbox) = hub.add_client(Role::Ui);
    hub.subscribe(ui, None, &["ui".to_string()]);
    let (core_end, ui_end) = UnixStream::pair().unwrap();
    let (_, writer) = core_end.into_split();
    tokio::spawn(write_loop(outbox, hub.clone(), writer));
    BufReader::new(ui_end).lines()
}

async fn next_ui_event(lines: &mut Lines<BufReader<UnixStream>>) -> (String, Value) {
    loop {
        let line = time::timeout(PROMPT, lines.next_line())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let message: Value = serde_json::from_str(&line).unwrap();
        if message["t"] == "ev" {
            let event = message["ev"].as_str().unwrap().to_string();
            return (event, message["data"].clone());
        }
    }
}

async fn offer_answered(hub: &Hub, key: &str) -> Result<Value, CmdError> {
    let (reply, answer) = Reply::local();
    let answered = Cmd {
        verb: offers::ANSWERED.into(),
        args: json!({"id": 1, "key": key}),
        from: Caller::CORE,
        reply,
    };
    offers::answered(hub, answered);
    answer.await.unwrap()
}

#[tokio::test]
async fn getting_an_offered_extension_opens_the_bluetooth_panel() {
    let hub = hub_with_devices();
    let mut events = ui_events(&hub);
    for key in ["get", "default"] {
        assert_eq!(offer_answered(&hub, key).await.unwrap(), json!({}));
        assert_eq!(
            next_ui_event(&mut events).await,
            (
                "ui.open".to_string(),
                json!({"panel": "bluetooth", "args": []})
            )
        );
    }
    let refused = offer_answered(&hub, "later").await.unwrap_err();
    assert_eq!(refused.code, "bad_request");
    assert!(time::timeout(BRIEFLY, events.next_line()).await.is_err());
}
