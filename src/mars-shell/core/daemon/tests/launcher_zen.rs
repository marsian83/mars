#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::env;
use std::fs;
use std::io::BufRead;
use std::io::BufReader;
use std::io::Read;
use std::io::Write;
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::path::PathBuf;
use std::process;
use std::sync::Arc;
use std::sync::Mutex;
use std::thread;
use std::time::Duration;
use std::time::Instant;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use common::Core;
use common::next;
use common::remove_dir_if_present;
use common::user_manager::FakeUserManager;
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use mars_core_proto::mirror::Mirror;
use rusqlite::Connection;
use serde_json::Value;
use serde_json::json;

const ZEN_PID: u32 = 4242;
const HYPRLAND_SIGNATURE: &str = "SIG";
const POLL: Duration = Duration::from_millis(50);
const WAIT_SECS: u64 = 5;
const PROFILE: &str = "abc123.Default (release)";
const OTHER_PROFILE: &str = "xyz789.Default Profile";
const HOUR_SECS: i64 = 3600;
const MICROSECONDS_PER_SECOND: i64 = 1_000_000;
const FIREFOX_ENTRY: &str =
    "[Desktop Entry]\nType=Application\nName=Firefox\nExec=sh\nIcon=firefox\n";
const ZEN_ENTRY: &str =
    "[Desktop Entry]\nType=Application\nName=Zen Browser\nExec=sh %u\nIcon=zen-browser\n";
const PROFILES: &str = "[Profile1]\nName=Other\nIsRelative=1\nPath=xyz789.Default Profile\nDefault=1\n\n[Profile0]\nName=Default (release)\nIsRelative=1\nPath=abc123.Default (release)\n\n[General]\nStartWithLastProfile=1\nVersion=2\n\n[Install4F96D1932A9F858E]\nDefault=abc123.Default (release)\nLocked=1\n";
const SCHEMA: &str = "PRAGMA journal_mode = WAL;
CREATE TABLE moz_places (id INTEGER PRIMARY KEY, url LONGVARCHAR, title LONGVARCHAR,
  hidden INTEGER DEFAULT 0 NOT NULL, frecency INTEGER DEFAULT -1 NOT NULL,
  last_visit_date INTEGER);
CREATE TABLE moz_bookmarks (id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER DEFAULT NULL,
  title LONGVARCHAR);";

struct Visit<'page> {
    url: &'page str,
    title: Option<&'page str>,
    frecency: i64,
    hours_ago: i64,
    hidden: bool,
}

const VISITED: [Visit<'static>; 5] = [
    Visit {
        url: "https://news.example.com/story",
        title: Some("Example story"),
        frecency: 500,
        hours_ago: 3,
        hidden: false,
    },
    Visit {
        url: "https://firefox-tips.example.net/",
        title: Some("Firefox tips"),
        frecency: 300,
        hours_ago: 50,
        hidden: false,
    },
    Visit {
        url: "https://example.org/redirect",
        title: Some("Example redirect"),
        frecency: 900,
        hours_ago: 1,
        hidden: true,
    },
    Visit {
        url: "file:///srv/example.txt",
        title: Some("Example file"),
        frecency: 900,
        hours_ago: 1,
        hidden: false,
    },
    Visit {
        url: "https://untitled.example.io/page",
        title: None,
        frecency: 50,
        hours_ago: 2,
        hidden: false,
    },
];

fn now_microseconds() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    i64::try_from(since.as_micros()).unwrap()
}

fn visit(browser: &Connection, page: &Visit) -> i64 {
    let visited = now_microseconds() - page.hours_ago * HOUR_SECS * MICROSECONDS_PER_SECOND;
    browser
        .execute(
            "INSERT INTO moz_places (url, title, hidden, frecency, last_visit_date)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            (
                page.url,
                page.title,
                i64::from(page.hidden),
                page.frecency,
                visited,
            ),
        )
        .unwrap();
    browser.last_insert_rowid()
}

fn bookmark(browser: &Connection, place: i64, title: &str) {
    browser
        .execute(
            "INSERT INTO moz_bookmarks (type, fk, title) VALUES (1, ?1, ?2)",
            (place, title),
        )
        .unwrap();
}

fn running_browser(places: &Path) -> Connection {
    let browser = Connection::open(places).unwrap();
    browser.execute_batch(SCHEMA).unwrap();
    browser
        .execute_batch("PRAGMA wal_autocheckpoint = 0; PRAGMA locking_mode = EXCLUSIVE;")
        .unwrap();
    browser
}

fn browse(browser: &Connection) {
    let example = visit(
        browser,
        &Visit {
            url: "https://www.example.org/",
            title: Some("Example Org home"),
            frecency: 100,
            hours_ago: 30,
            hidden: false,
        },
    );
    bookmark(browser, example, "Example");
    for page in &VISITED {
        visit(browser, page);
    }
}

fn watch_one_video_twice(browser: &Connection) {
    let visits = [
        (
            "https://video.example.com/watch?v=a&list=one",
            "(19) Lullaby - Video",
            40,
            1,
        ),
        (
            "https://video.example.com/watch?v=a",
            "(259) Lullaby - Video",
            30,
            4,
        ),
    ];
    for (url, title, frecency, hours_ago) in visits {
        visit(
            browser,
            &Visit {
                url,
                title: Some(title),
                frecency,
                hours_ago,
                hidden: false,
            },
        );
    }
}

fn visit_long_ago(browser: &Connection) {
    let forty_days = 40 * 24;
    visit(
        browser,
        &Visit {
            url: "https://old.songs.test/lullaby",
            title: Some("Old lullaby"),
            frecency: 900,
            hours_ago: forty_days,
            hidden: false,
        },
    );
    let saved = visit(
        browser,
        &Visit {
            url: "https://sheets.songs.test/lullaby",
            title: Some("Lullaby sheet music"),
            frecency: 10,
            hours_ago: forty_days,
            hidden: false,
        },
    );
    bookmark(browser, saved, "Lullaby sheet music");
}

struct World {
    dir: PathBuf,
    bin: PathBuf,
    places: PathBuf,
    variables: Vec<(String, String)>,
    _user_manager: FakeUserManager,
}

const SETTINGS_INDEX: &str = include_str!("../../../ui/qml/settings/index.json");

fn world(name: &str) -> World {
    let dir = env::temp_dir().join(format!("mars-core-zen-{}-{name}", process::id()));
    remove_dir_if_present(&dir);
    let apps = dir.join("data/applications");
    fs::create_dir_all(&apps).unwrap();
    fs::write(apps.join("firefox.desktop"), FIREFOX_ENTRY).unwrap();
    fs::write(apps.join("zen.desktop"), ZEN_ENTRY).unwrap();
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).unwrap();
    common::logging_script(&bin, "zen-browser", "");
    let user_manager = FakeUserManager::start();
    let zen = dir.join("zen");
    for profile in [PROFILE, OTHER_PROFILE] {
        fs::create_dir_all(zen.join(profile)).unwrap();
    }
    fs::write(zen.join("profiles.ini"), PROFILES).unwrap();
    let share = dir.join("prefix/share/mars");
    fs::create_dir_all(&share).unwrap();
    fs::write(share.join("settings-index.json"), SETTINGS_INDEX).unwrap();
    let path_in = |sub: &str| dir.join(sub).display().to_string();
    let variables = vec![
        ("XDG_DATA_HOME".to_string(), path_in("data")),
        ("XDG_DATA_DIRS".to_string(), path_in("none")),
        ("XDG_CONFIG_HOME".to_string(), path_in("config")),
        (
            "HYPRLAND_INSTANCE_SIGNATURE".to_string(),
            "none".to_string(),
        ),
        ("PATH".to_string(), format!("{}:/usr/bin", bin.display())),
        ("MARS_CORE_ZEN_HOME".to_string(), path_in("zen")),
        ("MARS_PREFIX".to_string(), path_in("prefix")),
        (
            "DBUS_SESSION_BUS_ADDRESS".to_string(),
            user_manager.address().to_string(),
        ),
    ];
    World {
        places: zen.join(PROFILE).join("places.sqlite"),
        dir,
        bin,
        variables,
        _user_manager: user_manager,
    }
}

fn start(world: &World) -> Core {
    start_modules(world, "launcher,spawn")
}

fn start_modules(world: &World, modules: &str) -> Core {
    let variables: Vec<(&str, &str)> = world
        .variables
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    Core::start_with(&["--modules", modules], &variables)
}

struct Results {
    client: Client,
    mirror: Mirror,
}

impl Results {
    fn follow(core: &Core) -> Results {
        let mut client = core.client(Role::Ctl);
        client.sub(&["launcher.results"]).unwrap().unwrap();
        let mut mirror = Mirror::new();
        while !mirror.ready("launcher.results") {
            mirror
                .apply(&next(&mut client, Duration::from_secs(3)))
                .unwrap();
        }
        Results { client, mirror }
    }

    #[track_caller]
    fn settled(&mut self, generation: i64) -> Value {
        let end = Instant::now() + Duration::from_secs(WAIT_SECS);
        loop {
            let results = self.mirror.get("launcher.results").unwrap().clone();
            if results["gen"] == generation && results["pending"] == false {
                return results;
            }
            assert!(Instant::now() < end, "not settled: {results}");
            if let Some(message) = self.client.recv_timeout(POLL).unwrap() {
                self.mirror.apply(&message).unwrap();
            }
        }
    }
}

fn typed(ui: &mut Client, results: &mut Results, generation: i64, text: &str) -> Value {
    ui.fire("launcher.query", json!({"gen": generation, "text": text}))
        .unwrap();
    results.settled(generation)
}

fn rows_seen(results: &Value) -> Vec<(String, String, String)> {
    results["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let text = |field: &str| row[field].as_str().unwrap_or("").to_string();
            (text("title"), text("sub"), text("caption"))
        })
        .collect()
}

fn seen(title: &str, sub: &str, caption: &str) -> (String, String, String) {
    (title.into(), sub.into(), caption.into())
}

fn show(ui: &mut Client, surfaces: &[&str]) {
    ui.call("ui.shown", json!({"surfaces": surfaces}))
        .unwrap()
        .unwrap();
}

fn browse_in_the_other_profile(world: &World) {
    let other = Connection::open(
        world
            .dir
            .join("zen")
            .join(OTHER_PROFILE)
            .join("places.sqlite"),
    )
    .unwrap();
    other.execute_batch(SCHEMA).unwrap();
    visit(
        &other,
        &Visit {
            url: "https://other.example.com/",
            title: Some("Example from another profile"),
            frecency: 9000,
            hours_ago: 1,
            hidden: false,
        },
    );
}

fn pages_rank_below_apps(ui: &mut Client, results: &mut Results) {
    let shown = typed(ui, results, 1, "exam");
    assert_eq!(
        rows_seen(&shown),
        [
            seen("Example", "example.org", "Bookmark"),
            seen("exam", "Search Google", "Web"),
            seen(
                "Example story",
                "news.example.com · visited 3 h ago",
                "History"
            ),
            seen(
                "untitled.example.io/page",
                "untitled.example.io · visited 2 h ago",
                "History"
            ),
        ],
        "a bookmark named by what's typed comes first, the web search stays above history, \
         a page without a title shows its address"
    );
    assert_eq!(shown["rows"][0]["lead"]["icons"], json!(["zen-browser"]));
    assert_eq!(shown["rows"][0]["id"], "page:https://www.example.org/");
    assert_eq!(
        shown["keep"], false,
        "the bookmark that joined at the top takes the selection"
    );
    let rows = rows_seen(&typed(ui, results, 2, "firefox"));
    assert_eq!(rows.first(), Some(&seen("Firefox", "", "Application")));
    assert_eq!(
        rows.last(),
        Some(&seen(
            "Firefox tips",
            "firefox-tips.example.net · visited 2 days ago",
            "History"
        )),
        "apps and settings stay above pages: {rows:?}"
    );
    assert!(rows.contains(&seen("Colours", "", "Settings › All Apps")));
    assert!(
        rows[1..rows.len() - 1]
            .iter()
            .all(|(_, _, caption)| caption.starts_with("Settings")),
        "only settings sit between the app and the pages: {rows:?}"
    );
}

fn one_row_per_page(ui: &mut Client, results: &mut Results) {
    let shown = typed(ui, results, 3, "lullaby");
    assert_eq!(
        rows_seen(&shown),
        [
            seen("Lullaby sheet music", "sheets.songs.test", "Bookmark"),
            seen("lullaby", "Search Google", "Web"),
            seen(
                "Lullaby - Video",
                "video.example.com · visited 1 h ago",
                "History"
            ),
        ],
        "visits of one page under other addresses and unread counts show once, \
         history older than 30 days is left out, bookmarks are kept whatever their age"
    );
}

fn no_pages_for_short_or_prefixed_queries(ui: &mut Client, results: &mut Results) {
    for (generation, text) in [(4, "ex"), (5, "?example"), (6, ":sh example")] {
        let shown = typed(ui, results, generation, text);
        let pages: Vec<&Value> = shown["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["id"].as_str().unwrap().starts_with("page:"))
            .collect();
        assert!(pages.is_empty(), "{text}: {shown}");
    }
}

fn enter_opens_the_page_in_zen(ui: &mut Client, results: &mut Results, bin: &Path) {
    typed(ui, results, 7, "exam");
    let reply = ui
        .call(
            "launcher.activate",
            json!({"gen": 7, "row": "page:https://www.example.org/"}),
        )
        .unwrap()
        .unwrap();
    assert_eq!(reply["close"], true);
    common::eventually(Duration::from_secs(3), || !common::calls(bin).is_empty());
    assert_eq!(common::calls(bin), ["zen-browser https://www.example.org/"]);
}

#[test]
fn bookmarks_and_history_rank_below_apps_and_open_in_zen() {
    let world = world("rank");
    let browser = running_browser(&world.places);
    browse(&browser);
    watch_one_video_twice(&browser);
    visit_long_ago(&browser);
    browse_in_the_other_profile(&world);
    let core = start(&world);
    let mut results = Results::follow(&core);
    let mut ui = core.client(Role::Ui);
    pages_rank_below_apps(&mut ui, &mut results);
    one_row_per_page(&mut ui, &mut results);
    no_pages_for_short_or_prefixed_queries(&mut ui, &mut results);
    enter_opens_the_page_in_zen(&mut ui, &mut results, &world.bin);
    drop(core);
    drop(browser);
    remove_dir_if_present(&world.dir);
}

#[test]
fn a_page_visited_while_zen_runs_shows_at_the_next_open() {
    let world = world("fresh");
    let browser = running_browser(&world.places);
    browse(&browser);
    let core = start(&world);
    let mut results = Results::follow(&core);
    let mut ui = core.client(Role::Ui);
    show(&mut ui, &["launcher"]);
    let shown = typed(&mut ui, &mut results, 1, "zebra");
    assert_eq!(rows_seen(&shown), [seen("zebra", "Search Google", "Web")]);

    assert!(
        Connection::open(&world.places)
            .unwrap()
            .query_row("SELECT count(*) FROM moz_places", [], |_| Ok(()))
            .is_err(),
        "the browser holds its database locked, as Zen does"
    );
    visit(
        &browser,
        &Visit {
            url: "https://zebra.example.com/",
            title: Some("Zebra crossings"),
            frecency: 10,
            hours_ago: 0,
            hidden: false,
        },
    );
    show(&mut ui, &[]);
    show(&mut ui, &["launcher"]);
    let shown = typed(&mut ui, &mut results, 2, "zebra");
    assert_eq!(
        rows_seen(&shown),
        [
            seen("zebra", "Search Google", "Web"),
            seen(
                "Zebra crossings",
                "zebra.example.com · visited just now",
                "History"
            ),
        ]
    );
    drop(core);
    drop(browser);
    remove_dir_if_present(&world.dir);
}

#[test]
fn no_pages_are_listed_once_zen_is_uninstalled() {
    let world = world("uninstalled");
    let browser = running_browser(&world.places);
    browse(&browser);
    fs::remove_file(world.dir.join("data/applications/zen.desktop")).unwrap();
    let core = start(&world);
    let mut results = Results::follow(&core);
    let mut ui = core.client(Role::Ui);
    let shown = typed(&mut ui, &mut results, 1, "example");
    assert_eq!(rows_seen(&shown), [seen("example", "Search Google", "Web")]);
    drop(core);
    drop(browser);
    remove_dir_if_present(&world.dir);
}

#[test]
fn an_unreadable_history_gives_no_pages() {
    let world = world("unreadable");
    fs::write(&world.places, "not a database").unwrap();
    let core = start(&world);
    let mut results = Results::follow(&core);
    let mut ui = core.client(Role::Ui);
    let shown = typed(&mut ui, &mut results, 1, "example");
    assert_eq!(rows_seen(&shown), [seen("example", "Search Google", "Web")]);
    let rows = rows_seen(&typed(&mut ui, &mut results, 2, "firefox"));
    assert_eq!(rows.first(), Some(&seen("Firefox", "", "Application")));
    assert!(rows.contains(&seen("Colours", "", "Settings › All Apps")));
    assert!(
        rows.iter()
            .all(|(_, _, caption)| caption != "History" && caption != "Bookmark"),
        "{rows:?}"
    );
    drop(core);
    remove_dir_if_present(&world.dir);
}

type Heard = Arc<Mutex<Vec<String>>>;

fn serve(listener: UnixListener, answer: impl Fn(&str) -> String + Send + 'static) -> Heard {
    let heard = Heard::default();
    let kept = Arc::clone(&heard);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut request = String::new();
            BufReader::new(&stream).read_line(&mut request).ok();
            let request = request.trim_end().to_string();
            (&stream).write_all(answer(&request).as_bytes()).ok();
            kept.lock().unwrap().push(request);
        }
    });
    heard
}

fn heard(requests: &Heard) -> Vec<String> {
    requests.lock().unwrap().clone()
}

fn fake_hyprland(run: &Path) -> Heard {
    let folder = run.join("hypr").join(HYPRLAND_SIGNATURE);
    fs::create_dir_all(&folder).unwrap();
    let listener = UnixListener::bind(folder.join(".socket.sock")).unwrap();
    let zen_window = |address: &str, title: &str, focused_before: u32| {
        json!({"address": address, "pid": ZEN_PID, "class": "zen", "initialClass": "zen",
               "title": title, "mapped": true, "workspace": {"name": "2"},
               "focusHistoryID": focused_before})
    };
    let queries = json!({
        "clients": [
            zen_window("0xa1", "Example story — Zen Browser", 1),
            zen_window("0xa2", "Mail inbox — Zen Browser", 0),
        ],
        "binds": [],
    });
    let heard = Heard::default();
    let kept = Arc::clone(&heard);
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut buffer = [0u8; 1024];
            let read = stream.read(&mut buffer).unwrap_or(0);
            let request = String::from_utf8_lossy(&buffer[..read]).to_string();
            let answer = match request.strip_prefix("j/") {
                Some(what) => queries[what].to_string(),
                None => "ok".to_string(),
            };
            stream.write_all(answer.as_bytes()).ok();
            kept.lock().unwrap().push(request);
        }
    });
    heard
}

fn fake_zen(folder: &Path) -> Heard {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis();
    let tabs = json!({"tabs": [
        {"id": "1", "title": "Example story", "url": "https://news.example.com/story",
         "space": "Work", "pinned": false, "essential": false, "selected": true,
         "last_used": now},
        {"id": "2", "title": "Example docs", "url": "https://docs.example.com/",
         "space": null, "pinned": true, "essential": false, "selected": false,
         "last_used": now - 60_000},
        {"id": "3", "title": "Mail inbox", "url": "https://mail.example.com/",
         "space": "Home", "pinned": false, "essential": true, "selected": true,
         "last_used": now - 120_000},
    ]});
    let listener = UnixListener::bind(folder.join(format!("{ZEN_PID}.sock"))).unwrap();
    serve(listener, move |request| match request {
        "tabs" => format!("{tabs}\n"),
        "focus 1" => "{\"ok\":true,\"title\":\"Example story — Zen Browser\"}\n".into(),
        "focus 3" => "{\"ok\":true,\"title\":\"Zen Browser\"}\n".into(),
        _ => "{\"ok\":false,\"error\":\"no such tab\"}\n".into(),
    })
}

fn zens_that_say_nothing(folder: &Path) {
    drop(UnixListener::bind(folder.join("999.sock")).unwrap());
    let old_hook = UnixListener::bind(folder.join("777.sock")).unwrap();
    thread::spawn(move || {
        for stream in old_hook.incoming().flatten() {
            drop(stream);
        }
    });
    let hung = UnixListener::bind(folder.join("555.sock")).unwrap();
    thread::spawn(move || {
        let held: Vec<_> = hung.incoming().flatten().collect();
        drop(held);
    });
    fs::write(folder.join("notes.txt"), "not a socket").unwrap();
}

fn tabs_world() -> (World, Heard, Heard) {
    tabs_world_named("tabs")
}

fn tabs_world_named(name: &str) -> (World, Heard, Heard) {
    let mut world = world(name);
    let run = world.dir.join("run");
    let browsers = world.dir.join("browsers");
    let tabs = browsers.join("zen");
    fs::create_dir_all(&tabs).unwrap();
    let hyprland = fake_hyprland(&run);
    let zen = fake_zen(&tabs);
    zens_that_say_nothing(&tabs);
    world
        .variables
        .retain(|(name, _)| name != "HYPRLAND_INSTANCE_SIGNATURE");
    world.variables.extend([
        ("XDG_RUNTIME_DIR".to_string(), run.display().to_string()),
        (
            "HYPRLAND_INSTANCE_SIGNATURE".to_string(),
            HYPRLAND_SIGNATURE.to_string(),
        ),
        (
            "MARS_CORE_BROWSER_SOCKETS".to_string(),
            browsers.display().to_string(),
        ),
    ]);
    (world, hyprland, zen)
}

fn enter_switches_zen_and_focuses_its_window(ui: &mut Client, hyprland: &Heard, zen: &Heard) {
    let reply = ui
        .call(
            "launcher.activate",
            json!({"gen": 2, "row": format!("tab:{ZEN_PID}:3")}),
        )
        .unwrap()
        .unwrap();
    assert_eq!(reply["close"], true);
    common::eventually(Duration::from_secs(3), || {
        heard(hyprland)
            .iter()
            .any(|request| request.starts_with("dispatch"))
    });
    let switched = ui
        .call("launcher.focus_tab", json!({"zen": ZEN_PID, "tab": "1"}))
        .unwrap();
    assert!(switched.is_ok(), "{switched:?}");
    let refused = ui
        .call("launcher.focus_tab", json!({"zen": ZEN_PID, "tab": "2"}))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "failed");
    let focus_requests: Vec<String> = heard(zen)
        .into_iter()
        .filter(|request| request.starts_with("focus"))
        .collect();
    assert_eq!(focus_requests, ["focus 3", "focus 1", "focus 2"]);
    let dispatched: Vec<String> = heard(hyprland)
        .into_iter()
        .filter(|request| !request.starts_with("j/"))
        .collect();
    assert_eq!(
        dispatched,
        [
            "dispatch hl.dsp.focus({ window = 'address:0xa2' })",
            "dispatch hl.dsp.focus({ window = 'address:0xa1' })",
        ],
        "the window whose title Zen gave, else that Zen's last focused one; a refusal focuses nothing"
    );
}

#[test]
fn open_tabs_rank_above_pages_and_enter_switches_to_them() {
    let (world, hyprland, zen) = tabs_world();
    let browser = running_browser(&world.places);
    browse(&browser);
    let core = start_modules(&world, "launcher,spawn,hypr");
    let mut results = Results::follow(&core);
    let mut ui = core.client(Role::Ui);
    let shown = typed(&mut ui, &mut results, 1, "exam");
    assert_eq!(
        rows_seen(&shown),
        [
            seen("Example story", "news.example.com · Work", "Switch to Tab"),
            seen("Example docs", "docs.example.com", "Switch to Tab"),
            seen("Mail inbox", "mail.example.com · Home", "Switch to Tab"),
            seen("Example", "example.org", "Bookmark"),
            seen("exam", "Search Google", "Web"),
            seen(
                "untitled.example.io/page",
                "untitled.example.io · visited 2 h ago",
                "History"
            ),
            seen(
                "Firefox tips",
                "firefox-tips.example.net · visited 2 days ago",
                "History"
            ),
        ],
        "tabs first; the open page's history row and its window's row show once, as the tab"
    );
    assert_eq!(shown["rows"][0]["id"], format!("tab:{ZEN_PID}:1"));
    assert_eq!(shown["rows"][0]["lead"]["running"], true);
    assert_eq!(shown["rows"][0]["lead"]["icons"], json!(["zen-browser"]));
    let shown = typed(&mut ui, &mut results, 2, "mail");
    assert_eq!(
        rows_seen(&shown)[0],
        seen("Mail inbox", "mail.example.com · Home", "Switch to Tab")
    );
    enter_switches_zen_and_focuses_its_window(&mut ui, &hyprland, &zen);
    drop(core);
    drop(browser);
    remove_dir_if_present(&world.dir);
}

#[test]
fn a_tab_of_another_hooked_browser_is_listed_and_shown_through_its_socket() {
    const FIREFOX_PID: u32 = 5150;
    let (world, _hyprland, _zen) = tabs_world_named("tabs-firefox");
    let firefox_folder = world.dir.join("browsers/firefox");
    fs::create_dir_all(&firefox_folder).unwrap();
    let listener = UnixListener::bind(firefox_folder.join(format!("{FIREFOX_PID}.sock"))).unwrap();
    let firefox = serve(listener, |request| match request {
        "tabs" => {
            "{\"tabs\":[{\"id\":\"7\",\"title\":\"Talk\",\"url\":\"https://talk.example.com/\"}]}\n"
                .into()
        }
        "focus 7" => "{\"ok\":true,\"title\":\"Talk — Firefox\"}\n".into(),
        _ => "{\"ok\":false}\n".into(),
    });
    let core = start_modules(&world, "launcher,spawn,hypr");
    let mut results = Results::follow(&core);
    let mut ui = core.client(Role::Ui);
    let shown = typed(&mut ui, &mut results, 1, "talk");
    assert_eq!(
        rows_seen(&shown)[0],
        seen("Talk", "talk.example.com", "Switch to Tab")
    );
    assert_eq!(shown["rows"][0]["id"], format!("tab:{FIREFOX_PID}:7"));
    assert!(
        shown["rows"][0]["lead"]["icons"].is_null(),
        "a browser with no window to take an icon from shows no Zen icon"
    );
    let refused = ui
        .call(
            "launcher.focus_tab",
            json!({"zen": FIREFOX_PID, "tab": "7"}),
        )
        .unwrap()
        .unwrap_err();
    assert_eq!(heard(&firefox), ["tabs", "focus 7"]);
    assert_eq!(
        refused.code, "not_found",
        "the tab is in front; Hyprland has no window of that browser to raise"
    );
    drop(core);
    remove_dir_if_present(&world.dir);
}
