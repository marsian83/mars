#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]
#![expect(
    clippy::unused_self,
    clippy::used_underscore_binding,
    reason = "zbus's interface macro fixes what the fakes' methods take"
)]

pub mod common;

use std::collections::HashMap;
use std::env;
use std::fs;
use std::fs::Permissions;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use common::{Bus, BusKind, Core, eventually, logging_script, snap, until};
use mars_core_proto::client::Client;
use mars_core_proto::mirror::Mirror;
use mars_core_proto::{FromCore, Role};
use rustix::process::{Pid, Signal, kill_process};
use serde_json::{Value, json};
use tokio::runtime::Runtime;
use zbus::Connection;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

const GB: u64 = 1_000_000_000;
const ROOT_DISK: &str = "/dev/mars-test-root";
const FILMS_DISK: &str = "/dev/mars-test-films";
const DRIVE_ID: &str = "Maker-Disk-1";
const DRIVE_PATH: &str = "/org/freedesktop/UDisks2/drives/Maker_Disk";
const SHOWN_WITHIN: Duration = Duration::from_secs(10);
const A_LOOK_ENDS_WITHIN: Duration = Duration::from_secs(40);
const A_COUNT_ENDS_WITHIN: Duration = Duration::from_secs(30);
const TWO_BEATS: Duration = Duration::from_secs(65);

struct About;

#[zbus::interface(name = "org.freedesktop.UDisks2.Drive")]
impl About {
    #[zbus(property)]
    fn id(&self) -> String {
        DRIVE_ID.into()
    }
    #[zbus(property)]
    fn vendor(&self) -> String {
        String::new()
    }
    #[zbus(property)]
    fn model(&self) -> String {
        "Maker Disk".into()
    }
}

struct Partition;

#[zbus::interface(name = "org.freedesktop.UDisks2.Block")]
impl Partition {
    #[zbus(property)]
    fn drive(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from(DRIVE_PATH).unwrap()
    }
}

struct Controller {
    errors: Arc<AtomicU64>,
}

#[zbus::interface(name = "org.freedesktop.UDisks2.NVMe.Controller")]
impl Controller {
    #[zbus(property)]
    fn smart_updated(&self) -> u64 {
        1
    }
    #[zbus(property)]
    fn smart_critical_warning(&self) -> Vec<String> {
        Vec::new()
    }
    fn smart_get_attributes(
        &self,
        _options: HashMap<String, OwnedValue>,
    ) -> HashMap<String, OwnedValue> {
        HashMap::from([
            ("avail_spare".to_string(), OwnedValue::from(100_u8)),
            ("spare_thresh".to_string(), OwnedValue::from(5_u8)),
            ("percent_used".to_string(), OwnedValue::from(3_u8)),
            (
                "media_errors".to_string(),
                OwnedValue::from(self.errors.load(Ordering::Relaxed)),
            ),
        ])
    }
}

async fn serve(address: &str, errors: Arc<AtomicU64>) -> Connection {
    let connection = zbus::connection::Builder::address(address)
        .unwrap()
        .serve_at("/org/freedesktop/UDisks2", zbus::fdo::ObjectManager)
        .unwrap()
        .serve_at(DRIVE_PATH, About)
        .unwrap()
        .serve_at(DRIVE_PATH, Controller { errors })
        .unwrap()
        .serve_at(
            "/org/freedesktop/UDisks2/block_devices/nvme0n1p2",
            Partition,
        )
        .unwrap()
        .build()
        .await
        .unwrap();
    connection
        .request_name("org.freedesktop.UDisks2")
        .await
        .unwrap();
    connection
}

struct World {
    root: PathBuf,
    system: Bus,
    session: Bus,
    errors: Arc<AtomicU64>,
    runtime: Runtime,
    udisks: Option<Connection>,
}

impl World {
    fn new(name: &str) -> World {
        let root = env::temp_dir().join(format!("mars-storage-{name}-{}", process::id()));
        common::remove_dir_if_present(&root);
        fs::create_dir_all(root.join("proc/self")).unwrap();
        let drive = root.join("sys/devices/pci0/nvme/nvme0/nvme0n1");
        fs::create_dir_all(&drive).unwrap();
        fs::create_dir_all(root.join("sys/class/block")).unwrap();
        symlink(&drive, root.join("sys/class/block/nvme0n1")).unwrap();
        let world = World {
            root,
            system: Bus::start(BusKind::System),
            session: Bus::start(BusKind::Session),
            errors: Arc::new(AtomicU64::new(7)),
            runtime: Runtime::new().unwrap(),
            udisks: None,
        };
        world.mounted(&[("/", ROOT_DISK), ("/mnt/Films", FILMS_DISK)]);
        world.left(100 * GB, 100 * GB);
        world
    }

    fn with_udisks(name: &str) -> World {
        let mut world = World::new(name);
        let errors = Arc::clone(&world.errors);
        world.udisks = Some(world.runtime.block_on(serve(&world.system.address, errors)));
        world
    }

    fn mounted(&self, mounts: &[(&str, &str)]) {
        let lines: Vec<String> = mounts
            .iter()
            .map(|(top, source)| format!("36 35 0:32 / {top} rw - ext4 {source} rw\n"))
            .collect();
        fs::write(self.root.join("proc/self/mountinfo"), lines.concat()).unwrap();
    }

    fn left(&self, root: u64, films: u64) {
        let total = 500 * GB;
        let text = format!("{ROOT_DISK} {total} {root}\n{FILMS_DISK} {total} {films}\n");
        fs::write(self.root.join("space"), text).unwrap();
    }

    fn window_pids(&self) -> Vec<Pid> {
        let pids = fs::read_to_string(self.root.join("window-pids")).unwrap_or_default();
        pids.lines()
            .filter_map(|pid| Pid::from_raw(pid.parse().ok()?))
            .collect()
    }

    fn core_with(&self, modules: &str) -> Core {
        self.core_started(&["--modules", modules])
    }

    fn core_started(&self, args: &[&str]) -> Core {
        let programs = self.root.join("bin");
        let pids = self.root.join("window-pids");
        let window = format!("echo $$ >> {}\nexec sleep 60", pids.display());
        fs::create_dir_all(&programs).unwrap();
        logging_script(&programs, "mars-ui", &window);
        let path = format!("{}:/usr/bin:/bin", programs.display());
        Core::start_with(
            args,
            &[
                ("DBUS_SYSTEM_BUS_ADDRESS", &self.system.address),
                ("DBUS_SESSION_BUS_ADDRESS", &self.session.address),
                ("MARS_SYSROOT", self.root.to_str().unwrap()),
                (
                    "MARS_STORAGE_SPACE",
                    self.root.join("space").to_str().unwrap(),
                ),
                ("MARS_STORAGE_SETTLED", "1"),
                ("PATH", &path),
            ],
        )
    }

    fn core(&self) -> Core {
        self.core_with("storage,notify")
    }
}

impl Drop for World {
    fn drop(&mut self) {
        for window in self.window_pids() {
            kill_process(window, Signal::TERM).ok();
        }
        common::remove_dir_if_present(&self.root);
    }
}

fn notes(core: &Core) -> Vec<String> {
    let list = snap(&core.socket(), "notify.list");
    let rows = list.as_array().cloned().unwrap_or_default();
    rows.iter()
        .filter_map(|row| row["summary"].as_str().map(String::from))
        .collect()
}

fn notes_after_a_look(core: &Core) -> Vec<String> {
    let mut client = core.client(Role::Ctl);
    client.call("storage.look", json!({})).unwrap().unwrap();
    let after_what_it_told = client.call("notify.nothing_by_this_name", json!({}));
    assert!(after_what_it_told.unwrap().is_err());
    notes(core)
}

fn popped_up(core: &Core) -> usize {
    let toasts = snap(&core.socket(), "notify.toasts");
    toasts.as_array().map_or(0, Vec::len)
}

fn dismiss_the_only_note(core: &Core) {
    let id = snap(&core.socket(), "notify.list")[0]["id"].clone();
    let mut client = core.client(Role::Ui);
    client
        .call("notify.dismiss", json!({"id": id}))
        .unwrap()
        .unwrap();
    let mut client = core.client(Role::Ctl);
    let after_it_was_heard = client.call("storage.nothing_by_this_name", json!({}));
    assert!(after_it_was_heard.unwrap().is_err());
}

fn counted(core: &Core) -> Vec<Value> {
    let mut client = core.client(Role::Ui);
    let topics = ["storage.disk", "storage.rows"];
    client.sub(&topics).unwrap().unwrap();
    let mut mirror = Mirror::new();
    let _done = until(&mut client, A_COUNT_ENDS_WITHIN, |message| {
        mirror.apply(message).unwrap();
        mirror
            .get("storage.disk")
            .is_some_and(|disk| disk["counting"] == false)
            && mirror.get("storage.rows").is_some()
    });
    topics
        .iter()
        .map(|topic| mirror.get(topic).cloned().unwrap_or_default())
        .collect()
}

#[test]
fn the_page_gets_rows_that_add_up_and_the_count_is_kept_for_the_user_only() {
    let world = World::new("page");
    let core = world.core();
    let cache = core.dir.join("cache/zen");
    fs::create_dir_all(&cache).unwrap();
    fs::write(cache.join("page"), vec![b'x'; 5_000_000]).unwrap();
    let seen = counted(&core);
    let (disk, rows) = (&seen[0], seen[1].as_array().unwrap());
    let sum: u64 = rows.iter().filter_map(|row| row["bytes"].as_u64()).sum();
    assert_eq!(Some(sum), disk["used"].as_u64(), "{rows:?}");
    let caches = rows.iter().find(|row| row["id"] == "browser_caches");
    let caches = caches.unwrap_or_else(|| panic!("no browser caches in {rows:?}"));
    assert_eq!(
        (&caches["kind"], &caches["known"]),
        (&json!("safe"), &json!("now"))
    );
    assert!(caches["bytes"].as_u64().unwrap() >= 5_000_000);
    let kept = core.dir.join("state/mars/storage-count.json");
    let mode = fs::metadata(&kept).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    assert!(!fs::read_to_string(&kept).unwrap().contains("zen"));
}

fn never_answers(file: &Path) {
    let only_mine = rustix::fs::Mode::from_raw_mode(0o600);
    let fifo = rustix::fs::FileType::Fifo;
    rustix::fs::mknodat(rustix::fs::CWD, file, fifo, only_mine, 0).unwrap();
}

fn a_swap_list_that_never_answers(world: &World) -> PathBuf {
    let swaps = world.root.join("proc/swaps");
    never_answers(&swaps);
    swaps
}

fn helpers_of(core: &Core) -> Vec<String> {
    let children = format!("/proc/{0}/task/{0}/children", core.pid());
    let children = fs::read_to_string(children).unwrap();
    children
        .split_whitespace()
        .map(ToString::to_string)
        .collect()
}

#[test]
fn a_page_that_closes_ends_its_count() {
    let world = World::new("page-closed");
    a_swap_list_that_never_answers(&world);
    let core = world.core();
    let mut client = core.client(Role::Ui);
    client.sub(&["storage.disk"]).unwrap().unwrap();
    eventually(SHOWN_WITHIN, || helpers_of(&core).len() == 1);
    drop(client);
    eventually(SHOWN_WITHIN, || helpers_of(&core).is_empty());
}

fn trashed(trash: &Path, bytes: usize) -> PathBuf {
    for folder in ["files", "info"] {
        fs::create_dir_all(trash.join(folder)).unwrap();
    }
    let old = trash.join("files/old");
    fs::write(&old, vec![b'x'; bytes]).unwrap();
    let from = "[Trash Info]\nPath=/tmp/old\nDeletionDate=2026-01-01T10:00:00\n";
    fs::write(trash.join("info/old.trashinfo"), from).unwrap();
    old
}

fn empties(core: &Core, trash: &Path, client: &mut Client, mirror: &mut Mirror) {
    let mut ctl = core.client(Role::Ctl);
    ctl.call("fileops.purge", json!({"trash": trash}))
        .unwrap()
        .unwrap();
    until(client, SHOWN_WITHIN, |message| {
        mirror.apply(message).unwrap();
        mirror
            .get("fileops.jobs")
            .is_some_and(|jobs| jobs[0]["phase"] == "done")
    });
}

#[test]
fn a_trash_emptied_while_the_page_was_closed_is_counted_when_it_opens_again() {
    let world = World::new("emptied-while-closed");
    let core = world.core_with("storage,notify,fileops");
    let trash = core.own_home().join(".local/share/Trash");
    trashed(&trash, 5_000_000);
    let holds_it = |rows: &Value| {
        let mut rows = rows.as_array().unwrap().iter();
        rows.any(|row| row["id"] == "trash" && row["bytes"].as_u64() >= Some(5_000_000))
    };
    assert!(holds_it(&counted(&core)[1]));
    eventually(SHOWN_WITHIN, || helpers_of(&core).is_empty());

    let mut client = core.client(Role::Ui);
    client.sub(&["fileops.jobs"]).unwrap().unwrap();
    let mut mirror = Mirror::new();
    empties(&core, &trash, &mut client, &mut mirror);
    client
        .sub(&["storage.rows", "storage.disk"])
        .unwrap()
        .unwrap();
    until(&mut client, A_COUNT_ENDS_WITHIN, |message| {
        mirror.apply(message).unwrap();
        mirror.get("storage.rows").is_some_and(|rows| {
            rows.as_array().is_some_and(|rows| !rows.is_empty()) && !holds_it(rows)
        })
    });
}

#[test]
fn emptying_the_trash_during_a_first_count_doesnt_start_it_over() {
    let world = World::new("emptied-meanwhile");
    let swaps = a_swap_list_that_never_answers(&world);
    let core = world.core_with("storage,notify,fileops");
    let trash = core.own_home().join(".local/share/Trash");
    let old = trashed(&trash, 3);

    let mut client = core.client(Role::Ui);
    client
        .sub(&["storage.disk", "fileops.jobs"])
        .unwrap()
        .unwrap();
    eventually(SHOWN_WITHIN, || helpers_of(&core).len() == 1);
    let counting = helpers_of(&core).remove(0);
    let mut mirror = Mirror::new();
    empties(&core, &trash, &mut client, &mut mirror);
    assert!(!old.exists());
    let watched_until = Instant::now() + Duration::from_millis(500);
    while Instant::now() < watched_until {
        assert!(helpers_of(&core).contains(&counting), "it started over");
        thread::sleep(Duration::from_millis(20));
    }

    fs::write(&swaps, "").unwrap();
    until(&mut client, A_COUNT_ENDS_WITHIN, |message| {
        mirror.apply(message).unwrap();
        mirror
            .get("storage.disk")
            .is_some_and(|disk| disk["counting"] == false)
    });
}

fn with_a_browser_cache(core: &Core) -> PathBuf {
    let page = core.dir.join("cache/zen/page");
    fs::create_dir_all(page.parent().unwrap()).unwrap();
    fs::write(&page, vec![b'x'; 5_000_000]).unwrap();
    page
}

fn has_browser_caches(rows: &Value) -> bool {
    let mut rows = rows.as_array().unwrap().iter();
    rows.any(|row| row["id"] == "browser_caches")
}

#[test]
fn a_row_is_removed_and_leaves_the_page() {
    let world = World::new("remove");
    let core = world.core();
    let page = with_a_browser_cache(&core);
    let mut client = core.client(Role::Ui);
    let topics = ["storage.disk", "storage.rows", "storage.removing"];
    client.sub(&topics).unwrap().unwrap();
    let refused = client.call("storage.remove", json!({"row": "app_data"}));
    assert_eq!(refused.unwrap().unwrap_err().code, "bad_request");
    let mut mirror = Mirror::new();
    let mut shows = |client: &mut Client, wanted: &dyn Fn(&Value, &Value) -> bool| {
        until(client, A_COUNT_ENDS_WITHIN, |message| {
            mirror.apply(message).unwrap();
            let topics = ["storage.disk", "storage.rows"].map(|topic| mirror.get(topic));
            matches!(topics, [Some(disk), Some(rows)] if wanted(disk, rows))
        });
    };
    shows(&mut client, &|disk, rows| {
        disk["counting"] == false && has_browser_caches(rows)
    });
    client
        .call("storage.remove", json!({"row": "browser_caches"}))
        .unwrap()
        .unwrap();
    shows(&mut client, &|_, rows| !has_browser_caches(rows));
    assert!(!page.exists());
    eventually(SHOWN_WITHIN, || {
        snap(&core.socket(), "storage.removing") == json!([])
    });
}

#[test]
fn a_page_opened_again_during_a_removal_counts_when_it_is_over() {
    let world = World::new("removal-goes-on");
    let core = world.core();
    let page = with_a_browser_cache(&core);
    counted(&core);
    let record = core.dir.join("state/mars/storage/set-aside.json");
    fs::create_dir_all(record.parent().unwrap()).unwrap();
    never_answers(&record);

    let mut client = core.client(Role::Ui);
    client.sub(&["storage.disk"]).unwrap().unwrap();
    client
        .call("storage.remove", json!({"row": "browser_caches"}))
        .unwrap()
        .unwrap();
    drop(client);
    eventually(SHOWN_WITHIN, || {
        snap(&core.socket(), "storage.disk")["total"] == Value::Null
    });

    let mut client = core.client(Role::Ui);
    client.sub(&["storage.disk"]).unwrap().unwrap();
    let mut mirror = Mirror::new();
    let mut shows = |client: &mut Client, wanted: &dyn Fn(&Value) -> bool| {
        until(client, A_COUNT_ENDS_WITHIN, |message| {
            mirror.apply(message).unwrap();
            mirror.get("storage.disk").is_some_and(wanted)
        });
    };
    shows(&mut client, &|disk| {
        disk["counting"] == true && disk["total"].is_u64()
    });
    assert!(page.exists());
    let answer = fs::File::options().write(true).open(&record).unwrap();
    fs::remove_file(&record).unwrap();
    drop(answer);
    shows(&mut client, &|disk| disk["counting"] == false);
    assert!(!page.exists());
}

const DOWNLOADED: &str = "var/cache/pacman/pkg/alice-2-1-any.pkg.tar.zst";

fn with_a_download(name: &str, pkexec: &str) -> World {
    let world = World::new(name);
    let download = world.root.join(DOWNLOADED);
    fs::create_dir_all(download.parent().unwrap()).unwrap();
    fs::write(&download, vec![b'x'; 5_000_000]).unwrap();
    fs::create_dir_all(world.root.join("var/lib/pacman/local/bob-1-1")).unwrap();
    fs::create_dir_all(world.root.join("bin")).unwrap();
    logging_script(&world.root.join("bin"), "pkexec", pkexec);
    world
}

fn safe_downloads(rows: &Value) -> Option<u64> {
    let mut rows = rows.as_array().into_iter().flatten();
    rows.find(|row| row["id"] == "app_downloads")?["safe_bytes"].as_u64()
}

#[test]
fn app_downloads_go_by_the_root_helper_alone() {
    let world = with_a_download("app-downloads", "");
    let download = world.root.join(DOWNLOADED);
    let answers = format!(
        "rm {}\necho '{{\"started\": true}}'\necho '{{\"done\": {{\"freed\": 5}}}}'",
        download.display()
    );
    logging_script(&world.root.join("bin"), "pkexec", &answers);
    let core = world.core();
    let seen = counted(&core);
    assert!(safe_downloads(&seen[1]).is_some_and(|bytes| bytes >= 5_000_000));
    let mut client = core.client(Role::Ui);
    client
        .sub(&["storage.disk", "storage.rows"])
        .unwrap()
        .unwrap();
    let asked = json!({"row": "app_downloads", "path": "/etc"});
    eventually(A_COUNT_ENDS_WITHIN, || {
        client
            .call("storage.remove", asked.clone())
            .unwrap()
            .is_ok()
    });
    eventually(A_COUNT_ENDS_WITHIN, || !download.exists());
    eventually(A_COUNT_ENDS_WITHIN, || {
        safe_downloads(&snap(&core.socket(), "storage.rows")).is_none()
    });
    assert_eq!(
        common::calls(&world.root.join("bin"))
            .iter()
            .filter(|call| call.starts_with("pkexec"))
            .collect::<Vec<_>>(),
        ["pkexec /usr/lib/mars/root/store-helper clear-downloads"]
    );
}

#[test]
fn a_password_nobody_types_leaves_the_row_and_says_nothing_and_a_refusal_says_why() {
    let world = with_a_download("app-downloads-refused", "exit 126");
    let core = world.core();
    let mut client = core.client(Role::Ui);
    let topics = ["storage.disk", "storage.rows", "storage.removing"];
    client.sub(&topics).unwrap().unwrap();
    let asked = json!({"row": "app_downloads"});
    let mut ask = || {
        eventually(A_COUNT_ENDS_WITHIN, || {
            client
                .call("storage.remove", asked.clone())
                .unwrap()
                .is_ok()
        });
    };
    ask();
    eventually(SHOWN_WITHIN, || {
        snap(&core.socket(), "storage.removing") == json!([])
    });
    let busy = "echo '{\"failed\": {\"code\": \"busy\"}}'\nexit 1";
    logging_script(&world.root.join("bin"), "pkexec", busy);
    ask();
    eventually(SHOWN_WITHIN, || {
        snap(&core.socket(), "storage.removing")
            == json!([{"id": "app_downloads", "state": "failed", "why": "busy"}])
    });
    assert!(world.root.join(DOWNLOADED).exists());
}

#[test]
fn a_password_window_that_stays_open_holds_up_no_count() {
    let world = with_a_download("app-downloads-waiting", "");
    let answered = world.root.join("answered");
    let waits = format!(
        "while [ -d {} ] && [ ! -e {} ]; do sleep 0.1; done\nexit 126",
        world.root.display(),
        answered.display()
    );
    logging_script(&world.root.join("bin"), "pkexec", &waits);
    let core = world.core();
    counted(&core);
    let mut client = core.client(Role::Ui);
    let topics = ["storage.disk", "storage.rows", "storage.removing"];
    client.sub(&topics).unwrap().unwrap();
    let asked = json!({"row": "app_downloads"});
    eventually(A_COUNT_ENDS_WITHIN, || {
        client
            .call("storage.remove", asked.clone())
            .unwrap()
            .is_ok()
    });
    client.unsub(&topics).unwrap();
    client.sub(&topics).unwrap().unwrap();
    eventually(A_COUNT_ENDS_WITHIN, || {
        safe_downloads(&snap(&core.socket(), "storage.rows")).is_some()
            && snap(&core.socket(), "storage.disk")["counting"] == false
    });
    assert_eq!(
        snap(&core.socket(), "storage.removing"),
        json!([{"id": "app_downloads", "state": "removing"}])
    );
    fs::write(answered, "").unwrap();
    eventually(SHOWN_WITHIN, || {
        snap(&core.socket(), "storage.removing") == json!([])
    });
}

#[test]
fn a_core_that_only_observes_removes_nothing() {
    let world = World::new("observes");
    let core = world.core_started(&["--modules", "storage,notify", "--observe"]);
    let page = with_a_browser_cache(&core);
    counted(&core);
    let mut client = core.client(Role::Ui);
    let refused = client.call("storage.remove", json!({"row": "browser_caches"}));
    assert_eq!(refused.unwrap().unwrap_err().code, "denied");
    assert!(page.exists());
}

fn health(core: &Core) -> Value {
    let mut client = core.client(Role::Ui);
    client.sub(&["storage.drive"]).unwrap().unwrap();
    let mut mirror = Mirror::new();
    let _told = until(&mut client, SHOWN_WITHIN, |message| {
        mirror.apply(message).unwrap();
        mirror
            .get("storage.drive")
            .is_some_and(|drive| drive["health"].is_object())
    });
    mirror.get("storage.drive").cloned().unwrap()["health"].take()
}

#[test]
fn the_page_says_how_homes_drive_is() {
    let world = World::with_udisks("health");
    world.mounted(&[("/", "/dev/nvme0n1p2")]);
    let core = world.core();
    let good = json!({"state": "good", "worn": 3, "errors": 7});
    assert_eq!(health(&core), good);
    let mut client = core.client(Role::Ctl);
    client.call("storage.look", json!({})).unwrap().unwrap();
    world.errors.store(8, Ordering::Relaxed);
    eventually(SHOWN_WITHIN, || health(&core)["state"] == "may_be_failing");
}

#[test]
fn an_open_page_counts_again_when_the_disk_fills_and_when_asked_after_a_failure() {
    let world = World::new("again");
    let core = world.core();
    let mut client = core.client(Role::Ui);
    client
        .sub(&["storage.disk", "storage.rows"])
        .unwrap()
        .unwrap();
    let mut mirror = Mirror::new();
    let mut shows = |client: &mut Client, wanted: &dyn Fn(&Value, &Value) -> bool| {
        until(client, A_COUNT_ENDS_WITHIN, |message| {
            mirror.apply(message).unwrap();
            let topics = ["storage.disk", "storage.rows"].map(|topic| mirror.get(topic));
            let [Some(disk), Some(rows)] = topics else {
                return false;
            };
            wanted(disk, rows)
        });
    };
    shows(&mut client, &|disk, _| disk["counting"] == false);
    let film = core.dir.join("cache/zen/film");
    fs::create_dir_all(film.parent().unwrap()).unwrap();
    let file = fs::File::create(&film).unwrap();
    rustix::fs::fallocate(&file, rustix::fs::FallocateFlags::empty(), 0, 300_000_000).unwrap();
    shows(&mut client, &|_, rows| {
        rows.as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == "browser_caches" && row["bytes"].as_u64() >= Some(300_000_000))
    });
    let helper = fs::read_to_string(format!("/proc/{0}/task/{0}/children", core.pid())).unwrap();
    let helper = Pid::from_raw(helper.trim().parse().unwrap()).unwrap();
    kill_process(helper, Signal::KILL).unwrap();
    shows(&mut client, &|disk, _| disk["failed"] == true);
    client.call("storage.count", json!({})).unwrap().unwrap();
    shows(&mut client, &|disk, _| disk["counting"] == false);
}

const NOTHING: [&str; 0] = [];
const COMPUTER_FULL: &str = "Your computer is almost full";
const FILMS_FULL: &str = "Films is almost full";
const MAY_BE_FAILING: &str = "A drive may be failing. Back up your files now";

#[test]
fn a_filling_disk_is_told_of_once_and_its_note_goes_when_there_is_room() {
    let world = World::new("full");
    let core = world.core();
    assert_eq!(notes_after_a_look(&core), NOTHING);
    world.left(100 * GB, 8 * GB);
    assert_eq!(notes_after_a_look(&core), [FILMS_FULL]);
    dismiss_the_only_note(&core);
    assert_eq!(notes_after_a_look(&core), NOTHING);
    world.left(9 * GB, 8 * GB);
    assert_eq!(notes_after_a_look(&core), [COMPUTER_FULL]);
    world.left(100 * GB, 4 * GB);
    assert_eq!(notes_after_a_look(&core), [FILMS_FULL]);
}

#[test]
fn a_note_nobody_dismissed_goes_back_into_the_panel_when_core_restarts() {
    let world = World::new("restarts");
    world.left(8 * GB, 100 * GB);
    let mut core = world.core();
    assert_eq!(notes_after_a_look(&core), [COMPUTER_FULL]);
    assert_eq!(popped_up(&core), 1);
    for _ in 0..2 {
        core.restart();
        assert_eq!(notes_after_a_look(&core), [COMPUTER_FULL]);
        assert_eq!(notes_after_a_look(&core), [COMPUTER_FULL], "once");
        assert_eq!(popped_up(&core), 0);
    }
    dismiss_the_only_note(&core);
    assert_eq!(notes_after_a_look(&core), NOTHING);
    core.restart();
    assert_eq!(notes_after_a_look(&core), NOTHING, "it was dismissed");
    world.left(4 * GB, 100 * GB);
    assert_eq!(notes_after_a_look(&core), [COMPUTER_FULL]);
    assert_eq!(popped_up(&core), 1);
}

#[test]
fn a_note_that_is_no_longer_true_stays_away_when_core_restarts() {
    let world = World::new("eased");
    world.left(8 * GB, 100 * GB);
    let mut core = world.core();
    assert_eq!(notes_after_a_look(&core), [COMPUTER_FULL]);
    core.stop();
    world.left(100 * GB, 100 * GB);
    core.restart();
    assert_eq!(notes_after_a_look(&core), NOTHING);
}

#[test]
fn a_click_on_a_note_opens_that_disk_and_counts_as_dismissed() {
    let world = World::new("clicks");
    world.left(8 * GB, 8 * GB);
    let core = world.core_with("storage,notify,explorer,settings");
    let mut window = core.client(Role::Ctl);
    window.sub(&["explorer.events"]).unwrap().unwrap();
    assert_eq!(notes_after_a_look(&core).len(), 2);
    let click = |summary: &str| {
        let list = snap(&core.socket(), "notify.list");
        let mut rows = list.as_array().unwrap().iter();
        let note = rows.find(|note| note["summary"] == summary).unwrap();
        let mut client = core.client(Role::Ui);
        client
            .call("notify.invoke", json!({"id": note["id"], "key": "default"}))
            .unwrap()
            .unwrap();
    };
    click(FILMS_FULL);
    eventually(SHOWN_WITHIN, || world.window_pids().len() == 1);
    window.call("explorer.ready", json!({})).unwrap().unwrap();
    until(
        &mut window,
        SHOWN_WITHIN,
        |msg| matches!(msg, FromCore::Ev { ev, data, .. } if ev == "explorer.show" && data["folders"] == json!(["/mnt/Films"])),
    );
    click(COMPUTER_FULL);
    eventually(SHOWN_WITHIN, || world.window_pids().len() == 2);
    assert_eq!(snap(&core.socket(), "settings.page")["page"], "storage");
    assert_eq!(notes_after_a_look(&core), NOTHING);
}

#[test]
fn a_disk_that_was_told_of_can_be_taken_away_and_come_back() {
    let world = World::new("unmounted");
    world.left(100 * GB, 8 * GB);
    let core = world.core();
    assert_eq!(notes_after_a_look(&core), [FILMS_FULL]);
    world.mounted(&[("/", ROOT_DISK)]);
    assert_eq!(notes_after_a_look(&core), NOTHING);
    world.mounted(&[("/", ROOT_DISK), ("/mnt/Films", FILMS_DISK)]);
    assert_eq!(notes_after_a_look(&core), NOTHING, "told already");
}

#[test]
fn a_disk_that_cannot_be_read_is_logged_once_and_keeps_its_note() {
    let world = World::new("unreadable");
    world.left(100 * GB, 8 * GB);
    let core = world.core();
    assert_eq!(notes_after_a_look(&core), [FILMS_FULL]);
    let only_the_root = format!("{ROOT_DISK} {} {}\n", 500 * GB, 100 * GB);
    fs::write(world.root.join("space"), only_the_root).unwrap();
    for _ in 0..3 {
        assert_eq!(notes_after_a_look(&core), [FILMS_FULL]);
    }
    let log = core.log();
    assert_eq!(log.matches("can't be read").count(), 1, "{log}");
    assert!(!log.contains("Films"), "{log}");
}

#[test]
fn what_could_not_be_saved_is_saved_at_a_later_look() {
    let world = World::new("unsaved");
    world.left(8 * GB, 100 * GB);
    let core = world.core();
    let folder = core.dir.join("state/mars");
    fs::create_dir_all(&folder).unwrap();
    fs::set_permissions(&folder, Permissions::from_mode(0o555)).unwrap();
    assert_eq!(notes_after_a_look(&core), [COMPUTER_FULL]);
    fs::set_permissions(&folder, Permissions::from_mode(0o755)).unwrap();
    let file = folder.join("storage-warnings.json");
    assert!(!file.exists());
    assert_eq!(notes_after_a_look(&core), [COMPUTER_FULL]);
    let kept = fs::metadata(&file).unwrap();
    assert_eq!(kept.permissions().mode() & 0o777, 0o600);
}

#[test]
fn a_drive_whose_errors_rise_is_told_of_and_old_errors_are_not() {
    let world = World::with_udisks("failing");
    let mut core = world.core();
    assert_eq!(notes_after_a_look(&core), NOTHING);
    world.errors.store(8, Ordering::Relaxed);
    assert_eq!(notes_after_a_look(&core), [MAY_BE_FAILING]);
    let list = snap(&core.socket(), "notify.list");
    let body = list[0]["body"].as_str().unwrap_or_default();
    assert!(
        body.starts_with("Maker Disk has new damaged spots"),
        "{body}"
    );
    core.restart();
    assert_eq!(notes_after_a_look(&core), [MAY_BE_FAILING]);
    assert_eq!(popped_up(&core), 0);
    dismiss_the_only_note(&core);
    core.restart();
    assert_eq!(notes_after_a_look(&core), NOTHING, "it was dismissed");
    assert!(!core.log().contains(DRIVE_ID), "{}", core.log());
}

#[test]
fn udisks_is_started_once_a_day_and_never_for_a_machine_without_drives() {
    let world = World::new("starting");
    let starts = world.root.join("starts");
    let script = world.root.join("fake-udisksd");
    fs::write(
        &script,
        format!("#!/bin/sh\necho started >> {}\nexit 1\n", starts.display()),
    )
    .unwrap();
    fs::set_permissions(&script, Permissions::from_mode(0o755)).unwrap();
    let service = format!(
        "[D-BUS Service]\nName=org.freedesktop.UDisks2\nExec={}\nUser=root\n",
        script.display()
    );
    let services = world.system.dir.join(common::BUS_SERVICES);
    fs::write(services.join("org.freedesktop.UDisks2.service"), service).unwrap();
    let started = || {
        fs::read_to_string(&starts)
            .unwrap_or_default()
            .lines()
            .count()
    };

    let block = world.root.join("sys/class/block/nvme0n1");
    let hidden = world.root.join("nvme0n1");
    fs::rename(&block, &hidden).unwrap();
    let mut core = world.core();
    assert_eq!(notes_after_a_look(&core), NOTHING);
    assert_eq!(started(), 0, "no drive to ask about");
    fs::rename(&hidden, &block).unwrap();
    assert_eq!(notes_after_a_look(&core), NOTHING);
    assert_eq!(started(), 1, "{}", core.log());
    assert_eq!(notes_after_a_look(&core), NOTHING);
    let no_word = core.log().matches("no word on the drives").count();
    assert_eq!(no_word, 1, "{}", core.log());
    core.restart();
    assert_eq!(notes_after_a_look(&core), NOTHING);
    assert_eq!(started(), 1, "tried today already");
}

#[test]
fn a_udisks_that_never_answers_is_given_up_on() {
    let world = World::new("silent");
    let never_polled_again = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let errors = Arc::clone(&world.errors);
    let _silent = never_polled_again.block_on(serve(&world.system.address, errors));
    let core = world.core();
    let mut client = core.client(Role::Ctl);
    let asked = Instant::now();
    client.call("storage.look", json!({})).unwrap().unwrap();
    assert!(asked.elapsed() < A_LOOK_ENDS_WITHIN);
    assert!(core.log().contains("no answer within"), "{}", core.log());
    assert!(!core.log().contains("panicked"), "{}", core.log());
}

#[test]
fn power_waking_core_is_enough_for_a_warning() {
    let world = World::new("beat");
    world.left(8 * GB, 100 * GB);
    let core = world.core_with("storage,notify,power");
    eventually(TWO_BEATS, || notes(&core) == [COMPUTER_FULL]);
}
