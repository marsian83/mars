#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use common::demo::{Follow, MethodCall, Setup};
use common::files::Tree;
use common::{Core, calls, eventually, logging_script};
use mars_core_proto::Role;
use regex::Regex;
use serde_json::{Value, json};

const ALICE: &str = "inbox.thread/Demo/alice@demo";
const BO: &str = "inbox.thread/Demo/bo@demo";
const TILE_AGENT: &str = "mars-inbox/1.0 (personal desktop messaging client)";
const PLACES: &str = r#"[{"display_name": "India Gate, Rajpath, New Delhi", "name": "India Gate", "lat": "28.6129", "lon": "77.2295"},
 {"display_name": "Gate Way, Somewhere", "name": "", "lat": "1.5", "lon": "2.5"},
 {"display_name": "Broken", "lat": "north", "lon": "1"}]"#;
const TYPING_TAKEN_BACK: Duration = Duration::from_secs(7);

#[derive(Clone, Copy)]
enum Tiles {
    Given,
    TooMany,
}

struct FakeWeb {
    address: String,
    asked: Arc<Mutex<Vec<String>>>,
}

fn answer(path: &str, tiles: Tiles) -> (u16, Vec<u8>) {
    if path.starts_with("/search?") {
        return (200, PLACES.as_bytes().to_vec());
    }
    match tiles {
        Tiles::Given => (200, b"\x89PNG made up".to_vec()),
        Tiles::TooMany => (429, b"slow down".to_vec()),
    }
}

fn fake_web(tiles: Tiles) -> FakeWeb {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let log = Arc::clone(&asked);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            reader.read_line(&mut first).unwrap();
            let path = first.split(' ').nth(1).unwrap_or("").to_string();
            let mut agent = String::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
                if let Some(value) = line.strip_prefix("User-Agent: ") {
                    agent = value.trim().to_string();
                }
            }
            log.lock().unwrap().push(format!("{path} {agent}"));
            let (status, body) = answer(&path, tiles);
            let head = format!(
                "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
        }
    });
    FakeWeb { address, asked }
}

impl FakeWeb {
    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

fn args(chat: &str, more: &Value) -> Value {
    let mut args = json!({"service": "Demo", "chat": chat});
    for (key, value) in more.as_object().unwrap() {
        args[key] = value.clone();
    }
    args
}

fn ok(ui: &mut Follow, verb: &str, chat: &str, more: &Value) -> Value {
    ui.client
        .call(verb, args(chat, more))
        .unwrap()
        .unwrap_or_else(|e| panic!("{verb}: {e:?}"))
}

fn told(calls: &[MethodCall], member: &str, args: &str) -> bool {
    calls.iter().any(|c| c.member == member && c.args == args)
}

fn times_told(calls: &[MethodCall], member: &str, args: &str) -> usize {
    calls
        .iter()
        .filter(|c| c.member == member && c.args == args)
        .count()
}

fn bubbles_say_their_words_time_and_ticks(ui: &mut Follow) {
    ui.until(10, "thread", |f| f.ids(ALICE).len() >= 11);
    let clock = Regex::new(r"^\d\d:\d\d$").unwrap();
    let theirs = ui.row(ALICE, "m1");
    assert_eq!(theirs["rich"], "Did you see the <b>forecast</b>?");
    assert!(
        clock.is_match(theirs["stamp"].as_str().unwrap()),
        "{theirs}"
    );
    assert_eq!(theirs.get("ticks"), None);
    let mine = ui.row(ALICE, "m5");
    assert_eq!(mine["ticks"], "read");
    assert!(mine["rich"].as_str().unwrap().contains(
        "<a href=\"https://example.org/routes/ridge_loop?v=2\">https://example.org/routes/ridge_loop?v=2</a>"
    ));
    assert_eq!(mine["edit_until"], mine["ts"].as_i64().unwrap() + 900);
    assert_eq!(mine["delete_until"], mine["ts"].as_i64().unwrap() + 172_800);
    assert_eq!(ui.row(ALICE, "m6")["ticks"], "delivered");
    assert_eq!(ui.row(ALICE, "m6")["big"], true);
    assert_eq!(
        ui.row(ALICE, "m2")["reaction_pills"],
        json!([{"emoji": "👍", "count": 2, "mine": true}, {"emoji": "❤️", "count": 1, "mine": false}])
    );
    let photo = ui.row(ALICE, "m4");
    assert_eq!(
        (photo["rich"].clone(), photo["caption"].clone()),
        (json!(""), json!(""))
    );
    assert!(photo["moment"].as_str().unwrap().contains(", "));
}

fn places_get_their_maps(ui: &mut Follow, web: &FakeWeb, cache: &Path) {
    ui.until(10, "bo's thread", |f| {
        f.ids(BO).contains(&"m20".to_string())
    });
    assert_eq!(ui.row(BO, "m20")["place_line"], "28.61290, 77.22950");
    ui.until(10, "tiles", |f| {
        f.row(BO, "m20")["map_tiles"]
            .as_array()
            .is_some_and(|t| t.len() >= 4)
    });
    for tile in ui.row(BO, "m20")["map_tiles"].as_array().unwrap() {
        let path = PathBuf::from(tile["path"].as_str().unwrap());
        assert!(
            path.starts_with(cache.join("mars/maps/16")),
            "{}",
            path.display()
        );
        assert_eq!(fs::read(&path).unwrap(), b"\x89PNG made up");
    }
    let asked = web.asked();
    assert!(
        asked
            .iter()
            .all(|a| a.starts_with("/16/") && a.ends_with(TILE_AGENT)),
        "{asked:?}"
    );
}

fn reads_come_formatted(ui: &mut Follow, web: &FakeWeb) {
    let found = ok(
        ui,
        "inbox.search",
        "alice@demo",
        &json!({"query": " forecast "}),
    );
    assert_eq!(found["said"], "1 found");
    assert_eq!(
        found["rows"][0]["words"],
        "Alice Smith: Did you see the *<b>forecast</b>*?"
    );
    let info = ok(
        ui,
        "inbox.message_info",
        "alice@demo",
        &json!({"message": "m5"}),
    );
    let rows = &info["sections"][0]["rows"];
    assert_eq!(
        (rows[0]["name"].clone(), rows[1]["name"].clone()),
        (json!("Read"), json!("Delivered"))
    );
    let group = ok(ui, "inbox.chat_info", "trek@demo", &json!({}));
    assert_eq!(group["sub"], "Group · 3 members");
    assert!(
        group["made"]
            .as_str()
            .unwrap()
            .starts_with("Made by Dev on ")
    );
    assert_eq!(group["can_invite"], true);
    assert_eq!(group["members"][0]["role_name"], "Admin");
    assert_eq!(group["members"][2]["you"], true);
    let person = ok(ui, "inbox.chat_info", "alice@demo", &json!({}));
    assert_eq!(
        (person["sub"].clone(), person["about"].clone()),
        (json!("+00 5550 1234"), json!("Out on the hills"))
    );
    assert_eq!(person["expiration_name"], "Off");
    assert_eq!(person["lengths"].as_array().map(Vec::len), Some(4));
    let places = ok(
        ui,
        "inbox.place_search",
        "",
        &json!({"query": "India Gate"}),
    );
    assert_eq!(
        places["places"],
        json!([{"name": "India Gate", "address": "Rajpath, New Delhi", "latitude": 28.6129, "longitude": 77.2295},
               {"name": "Gate Way", "address": "Somewhere", "latitude": 1.5, "longitude": 2.5}])
    );
    assert!(web.asked().iter().any(|a| a.starts_with(
        "/search?q=India+Gate&format=jsonv2&limit=6&addressdetails=0 mars-shell inbox (place sharing)"
    )));
}

const PLAIN_ACTS: [(&str, &str, &str, &str, &str); 24] = [
    (
        "inbox.edit",
        "alice@demo",
        r#"{"message": "m5", "text": "hi @Alice K", "mentions": [{"name": "Alice K", "id": "91555@s.whatsapp.net"}]}"#,
        "Edit",
        r#"("alice@demo", "m5", "hi @91555")"#,
    ),
    (
        "inbox.delete",
        "alice@demo",
        r#"{"message": "m3", "everyone": false}"#,
        "Delete",
        r#"("alice@demo", "m3", false)"#,
    ),
    (
        "inbox.forward",
        "alice@demo",
        r#"{"message": "m1", "to": "bo@demo"}"#,
        "Forward",
        r#"("alice@demo", "m1", "bo@demo")"#,
    ),
    (
        "inbox.star",
        "alice@demo",
        r#"{"message": "m1", "starred": true}"#,
        "Star",
        r#"("alice@demo", "m1", true)"#,
    ),
    (
        "inbox.pin_message",
        "alice@demo",
        r#"{"message": "m1", "length": "week"}"#,
        "PinMessage",
        r#"("alice@demo", "m1", uint32 604800)"#,
    ),
    (
        "inbox.vote",
        "trek@demo",
        r#"{"message": "m1", "options": ["a", "b"]}"#,
        "Vote",
        r#"("trek@demo", "m1", ["a", "b"])"#,
    ),
    (
        "inbox.played",
        "trek@demo",
        r#"{"message": "m3"}"#,
        "Played",
        r#"("trek@demo", "m3")"#,
    ),
    (
        "inbox.record",
        "trek@demo",
        "{}",
        "Record",
        r#"("trek@demo",)"#,
    ),
    (
        "inbox.stop_recording",
        "trek@demo",
        r#"{"send": true}"#,
        "StopRecording",
        "(true,)",
    ),
    (
        "inbox.send_file",
        "bo@demo",
        r#"{"path": "/tmp/r.jpg", "text": "the receipt"}"#,
        "SendFile",
        r#"("bo@demo", "/tmp/r.jpg", "the receipt")"#,
    ),
    (
        "inbox.send_poll",
        "trek@demo",
        r#"{"question": "When?", "options": ["Sat", "Sun"], "selectable": 1}"#,
        "SendPoll",
        r#"("trek@demo", "When?", ["Sat", "Sun"], uint32 1)"#,
    ),
    (
        "inbox.send_contact",
        "trek@demo",
        r#"{"person": "alice@demo"}"#,
        "SendContact",
        r#"("trek@demo", "alice@demo")"#,
    ),
    (
        "inbox.send_place",
        "trek@demo",
        r#"{"latitude": 28.5, "longitude": 77.25, "name": "Here", "address": "There"}"#,
        "SendPlace",
        r#"("trek@demo", 28.5, 77.25, "Here", "There")"#,
    ),
    (
        "inbox.pin",
        "mum@demo",
        r#"{"pinned": true}"#,
        "Pin",
        r#"("mum@demo", true)"#,
    ),
    (
        "inbox.archive",
        "mum@demo",
        r#"{"archived": false}"#,
        "Archive",
        r#"("mum@demo", false)"#,
    ),
    (
        "inbox.mute",
        "mum@demo",
        r#"{"seconds": -1}"#,
        "MuteChat",
        r#"("mum@demo", int64 -1)"#,
    ),
    (
        "inbox.mark_unread",
        "bo@demo",
        "{}",
        "MarkUnread",
        r#"("bo@demo",)"#,
    ),
    (
        "inbox.set_expiration",
        "trek@demo",
        r#"{"length": 86400}"#,
        "SetExpiration",
        r#"("trek@demo", uint32 86400)"#,
    ),
    (
        "inbox.block",
        "bo@demo",
        r#"{"blocked": true}"#,
        "Block",
        r#"("bo@demo", true)"#,
    ),
    (
        "inbox.leave",
        "trek@demo",
        "{}",
        "Leave",
        r#"("trek@demo",)"#,
    ),
    (
        "inbox.change_member",
        "trek@demo",
        r#"{"member": "dev@demo", "to": "admin"}"#,
        "ChangeMember",
        r#"("trek@demo", "dev@demo", "admin")"#,
    ),
    (
        "inbox.status_post",
        "",
        r##"{"text": " Off to the hills ", "background": "#5696FF"}"##,
        "PostStatus",
        r#"("Off to the hills", uint32 5674751)"#,
    ),
    (
        "inbox.call_start",
        "alice@demo",
        r#"{"video": true}"#,
        "StartVideoCall",
        r#"("alice@demo",)"#,
    ),
    (
        "inbox.account_password",
        "",
        r#"{"password": "made up"}"#,
        "Password",
        r#"("made up",)"#,
    ),
];

fn messages_and_chats_are_acted_on(ui: &mut Follow, setup: &Setup) {
    for (verb, chat, more, _, _) in PLAIN_ACTS {
        ok(ui, verb, chat, &serde_json::from_str(more).unwrap());
    }
    let pressed = ok(
        ui,
        "inbox.press",
        "alice@demo",
        &json!({"message": "m8", "row": 1, "column": 2}),
    );
    assert_eq!(pressed, json!({"answer": "Pressed 1,2"}));
    let link = ok(ui, "inbox.invite_link", "trek@demo", &json!({}));
    assert_eq!(link, json!({"link": "https://chat.example/invite/demo"}));
    let fetched = ok(
        ui,
        "inbox.fetch",
        "alice@demo",
        &json!({"message": "m4", "open": false}),
    );
    assert!(
        fetched["path"]
            .as_str()
            .unwrap()
            .ends_with("mars-inbox-demo-status.png")
    );
    ui.until(5, "starred", |f| {
        f.row(ALICE, "m1")["stamp"]
            .as_str()
            .unwrap()
            .starts_with("\u{2605} ")
    });
    let starred = ok(ui, "inbox.starred", "", &json!({}));
    assert_eq!(starred["rows"][0]["chat_name"], "Alice Smith");
    assert_eq!(
        starred["rows"][0]["words"],
        "Alice Smith: Did you see the *forecast*?"
    );
    let calls = setup.calls();
    for (verb, _, _, member, said) in PLAIN_ACTS {
        assert!(
            told(&calls, member, said),
            "{verb}: {member}{said} not in {calls:?}"
        );
    }
    assert!(told(&calls, "MediaAsked", r#"("alice@demo", "m4")"#));
    assert!(told(&calls, "InviteLink", r#"("trek@demo", false)"#));
}

fn typing_is_told_once_then_taken_back(ui: &mut Follow, setup: &Setup) {
    for _ in 0..3 {
        ok(ui, "inbox.typing", "alice@demo", &json!({"what": "typing"}));
    }
    eventually(TYPING_TAKEN_BACK, || {
        told(&setup.calls(), "Typing", r#"("alice@demo", "")"#)
    });
    assert_eq!(
        times_told(&setup.calls(), "Typing", r#"("alice@demo", "typing")"#),
        1
    );
}

fn an_unsent_message_stays_until_sent_again_or_dropped(ui: &mut Follow) {
    let refused = ui
        .client
        .call("inbox.send", args("alice@demo", &json!({"text": "!fail"})))
        .unwrap()
        .unwrap_err();
    let mine = refused.detail.as_ref().unwrap()["message"]
        .as_str()
        .unwrap()
        .to_string();
    ui.until(5, "marked unsent", |f| {
        f.row(ALICE, &mine)["ticks"] == "failed"
    });
    let again = ui
        .client
        .call(
            "inbox.send_again",
            args("alice@demo", &json!({"message": mine})),
        )
        .unwrap()
        .unwrap_err();
    assert_eq!(again.code, "failed");
    let second = again.detail.as_ref().unwrap()["message"]
        .as_str()
        .unwrap()
        .to_string();
    ui.until(5, "the first gone", |f| {
        f.row(ALICE, &mine).is_null() && f.row(ALICE, &second)["ticks"] == "failed"
    });
    ok(
        ui,
        "inbox.drop_unsent",
        "alice@demo",
        &json!({"message": second}),
    );
    ui.until(5, "dropped", |f| f.row(ALICE, &second).is_null());
}

fn open_picks(ui: &Follow) -> usize {
    ui.get("prompts").as_array().map_or(0, Vec::len)
}

fn the_ui_answers_the_pick_a_caller_makes(
    ui: &mut Follow,
    core: &Core,
    verb: &'static str,
    more: &Value,
    chosen: &Path,
) -> (Value, Value) {
    let mut caller = core.client(Role::Ctl);
    let more = args("alice@demo", more);
    let call = thread::spawn(move || caller.call(verb, more).unwrap().unwrap());
    ui.until(5, "the pick is asked", |f| open_picks(f) > 0);
    let row = ui.get("prompts")[0].clone();
    ui.client
        .call("prompt.answer", json!({"id": row["id"], "paths": [chosen]}))
        .unwrap()
        .unwrap();
    (row, call.join().unwrap())
}

fn files_are_chosen_through_the_shell_picker(ui: &mut Follow, core: &Core, chosen: &Path) {
    ui.client.sub(&["prompts"]).unwrap().unwrap();
    let (row, answer) =
        the_ui_answers_the_pick_a_caller_makes(ui, core, "inbox.choose_file", &json!({}), chosen);
    assert_eq!(answer, json!({"path": chosen}));
    assert_eq!(row["title"], "Send a photo or a file");
    assert_eq!(row["multiple"], false);
    ui.until(5, "the pick is closed", |f| open_picks(f) == 0);
    let (row, _) = the_ui_answers_the_pick_a_caller_makes(
        ui,
        core,
        "inbox.pick_file",
        &json!({"purpose": "status"}),
        chosen,
    );
    assert_eq!(row["title"], "A photo or a video for your Status");
    assert_eq!(row["multiple"], false);
}

fn accounts_go_through_their_units(ui: &mut Follow, setup: &Setup, bin: &Path) {
    ok(ui, "inbox.account_add", "", &json!({"unit": "whatsapp"}));
    ok(ui, "inbox.account_remove", "", &json!({"name": "Demo"}));
    assert!(setup.calls().iter().any(|c| c.member == "Logout"));
    assert_eq!(
        calls(bin),
        [
            "systemctl --user reset-failed mars-inbox@whatsapp.service",
            "systemctl --user enable --now mars-inbox@whatsapp.service",
            "systemctl --user disable --now mars-inbox@demo.service",
        ]
    );
}

fn a_forum_topic_shows_its_own_messages(ui: &mut Follow, setup: &Setup) {
    let topic = "inbox.thread/Demo/trek@demo/1";
    ui.client.sub(&[topic]).unwrap().unwrap();
    ui.until(10, "the topic's messages", |f| {
        f.ids(topic)
            .iter()
            .filter(|id| !id.starts_with('#'))
            .cloned()
            .collect::<Vec<_>>()
            == ["m1", "m2"]
    });
    assert_eq!(ui.get(topic)[0]["type"], "day");
    assert!(told(
        &setup.calls(),
        "ViewingTopic",
        r#"("trek@demo", uint32 1)"#
    ));
    ui.client.unsub(&[topic]).unwrap();
    eventually(Duration::from_secs(5), || {
        told(&setup.calls(), "ViewingTopic", r#"("trek@demo", uint32 0)"#)
    });
}

fn folders_and_tints_are_given(ui: &mut Follow) {
    ui.client
        .sub(&["inbox.folders/Demo", "inbox.overview"])
        .unwrap()
        .unwrap();
    ui.until(5, "folders", |f| {
        f.ids("inbox.folders/Demo") == ["0", "1", "2"]
    });
    assert_eq!(
        ui.get("inbox.folders/Demo")[1],
        json!({"id": "1", "key": 1, "name": "Trips", "count": 5, "label": false})
    );
    ui.until(5, "views", |f| {
        f.get("inbox.overview")["views"]
            .as_array()
            .is_some_and(|v| v.len() > 2)
    });
    let views = ui.get("inbox.overview")["views"].clone();
    let demo = views
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["view"] == "Demo")
        .unwrap();
    assert_eq!(demo["tint"], "fg");
}

fn a_dev_core_reads_and_shows_cached_maps(setup: &Setup, cache: &Path, web: &FakeWeb) {
    let asked_before = web.asked().len();
    let core = Core::start_with(
        &["--modules", "inbox", "--observe"],
        &[
            ("DBUS_SESSION_BUS_ADDRESS", setup.bus.address.as_str()),
            ("XDG_CACHE_HOME", cache.to_str().unwrap()),
            ("MARS_CORE_MAP_TILES", web.address.as_str()),
        ],
    );
    let mut ui = Follow::new(&core, Role::Ui, &[BO, ALICE]);
    ui.until(10, "cached tiles", |f| {
        f.row(BO, "m20")["map_tiles"]
            .as_array()
            .is_some_and(|t| t.len() >= 4)
    });
    let found = ok(
        &mut ui,
        "inbox.search",
        "bo@demo",
        &json!({"query": "send the receipt"}),
    );
    assert_eq!(found["said"], "1 found");
    let denied = ui
        .client
        .call(
            "inbox.star",
            args("alice@demo", &json!({"message": "m1", "starred": false})),
        )
        .unwrap()
        .unwrap_err();
    assert_eq!(denied.code, "denied");
    assert_eq!(web.asked().len(), asked_before);
}

#[test]
fn the_conversation_is_formatted_read_and_acted_on() {
    let mut setup = Setup::start();
    let web = fake_web(Tiles::Given);
    let tree = Tree::new("conversation");
    let chosen = tree.home.join("Documents/a b.png");
    fs::write(&chosen, b"\x89PNG").unwrap();
    let scratch = tempdir("conversation");
    let (cache, bin) = (scratch.join("cache"), scratch.join("bin"));
    fs::create_dir_all(&bin).unwrap();
    logging_script(&bin, "systemctl", "exit 0");
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let nominatim = format!("{}/search", web.address);
    let core = tree.core_with_modules(
        "inbox,files",
        &[],
        &[
            ("DBUS_SESSION_BUS_ADDRESS", setup.bus.address.as_str()),
            ("XDG_CACHE_HOME", cache.to_str().unwrap()),
            ("MARS_CORE_MAP_TILES", web.address.as_str()),
            ("MARS_CORE_NOMINATIM", nominatim.as_str()),
            ("PATH", path.as_str()),
        ],
    );
    let mut ui = Follow::new(&core, Role::Ui, &[ALICE, BO]);
    bubbles_say_their_words_time_and_ticks(&mut ui);
    places_get_their_maps(&mut ui, &web, &cache);
    reads_come_formatted(&mut ui, &web);
    messages_and_chats_are_acted_on(&mut ui, &setup);
    typing_is_told_once_then_taken_back(&mut ui, &setup);
    an_unsent_message_stays_until_sent_again_or_dropped(&mut ui);
    files_are_chosen_through_the_shell_picker(&mut ui, &core, &chosen);
    a_dev_core_reads_and_shows_cached_maps(&setup, &cache, &web);
    a_forum_topic_shows_its_own_messages(&mut ui, &setup);
    folders_and_tints_are_given(&mut ui);
    accounts_go_through_their_units(&mut ui, &setup, &bin);
    setup.stop_demo_and_take_calls();
    fs::remove_dir_all(&scratch).ok();
}

#[test]
fn told_to_slow_down_the_map_asks_no_more() {
    let setup = Setup::start();
    let web = fake_web(Tiles::TooMany);
    let scratch = tempdir("slow");
    let cache = scratch.join("cache");
    let core = Core::start_with(
        &["--modules", "inbox"],
        &[
            ("DBUS_SESSION_BUS_ADDRESS", setup.bus.address.as_str()),
            ("XDG_CACHE_HOME", cache.to_str().unwrap()),
            ("MARS_CORE_MAP_TILES", web.address.as_str()),
        ],
    );
    let mut ui = Follow::new(&core, Role::Ui, &[BO, "inbox.thread/Demo/mum@demo"]);
    ui.until(10, "bo's place", |f| f.ids(BO).contains(&"m20".to_string()));
    ui.until(10, "mum's place", |f| {
        f.ids("inbox.thread/Demo/mum@demo")
            .contains(&"m2".to_string())
    });
    eventually(Duration::from_secs(3), || !web.asked().is_empty());
    thread::sleep(Duration::from_secs(1));
    assert!(web.asked().len() <= 2, "{:?}", web.asked());
    assert_eq!(ui.row(BO, "m20")["map_tiles"], json!([]));
    fs::remove_dir_all(&scratch).ok();
}

fn tempdir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mars-inbox-{name}-{}", std::process::id()));
    fs::remove_dir_all(&dir).ok();
    fs::create_dir_all(&dir).unwrap();
    dir
}
