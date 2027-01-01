#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::env;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;
use std::time::Instant;

use common::Core;
use common::calls;
use common::eventually;
use common::logging_script;
use common::snap;
use common::wl_copy_logging_its_text;
use mars_core_proto::FromCore;
use mars_core_proto::ListOp;
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use serde_json::json;

const FAKE_CLIPHIST: &str = "case \"$1\" in
  -preview-width) printf '3\\t[[ binary data 1 KiB png 10x10 ]]\\n2\\t #aabbcc \\n1\\thello world\\n' ;;
  decode) printf 'PNG' ;;
esac
";
const FAKE_FFMPEG: &str = "cat > /dev/null\nprintf 'THUMB'\n";

fn scratch(name: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!("mars-core-clip-{}-{name}", std::process::id()));
    fs::remove_dir_all(&dir).ok();
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn set_shown(ui: &mut Client, surfaces: &[&str]) {
    ui.call("ui.shown", json!({"surfaces": surfaces}))
        .unwrap()
        .unwrap();
}

fn first_thumbnail_arrives(core: &Core) {
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "clipboard.items")[0]["thumb"].is_string()
    });
}

fn rows_are_read_with_a_thumbnail(core: &Core) {
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "clipboard")["state"] == "ready"
    });
    assert_eq!(snap(&core.socket(), "clipboard")["total"], 3);
    first_thumbnail_arrives(core);
    let rows = snap(&core.socket(), "clipboard.items");
    assert_eq!(rows[0]["title"], "image · png · 10×10 · 1 KiB");
    assert_eq!(
        (rows[1]["kind"].clone(), rows[1]["color"].clone()),
        (json!("color"), json!("#aabbcc"))
    );
    assert_eq!(rows[2]["haystack"], " hello world");
    let thumbnail = PathBuf::from(rows[0]["thumb"].as_str().unwrap());
    assert!(
        thumbnail.starts_with(core.dir.join("cache/mars/clipthumbs")),
        "{}",
        thumbnail.display()
    );
    assert_eq!(fs::read(&thumbnail).unwrap(), b"THUMB");
}

fn second_open_reads_again_but_thumbnails_from_cache(calls: &str) {
    assert_eq!(
        calls.matches("cliphist -preview-width 400 list").count(),
        2,
        "{calls}"
    );
    assert_eq!(calls.matches("cliphist decode 3").count(), 1, "{calls}");
    assert_eq!(calls.matches("ffmpeg ").count(), 1, "{calls}");
    assert!(
        !calls.contains("delete") && !calls.contains("wl-copy"),
        "{calls}"
    );
}

#[test]
fn history_while_shown_with_thumbnails() {
    let bin = scratch("bin");
    logging_script(&bin, "cliphist", FAKE_CLIPHIST);
    logging_script(&bin, "ffmpeg", FAKE_FFMPEG);
    let path = format!("{}:{}", bin.display(), env::var("PATH").unwrap_or_default());
    let core = Core::start_with(&["--modules", "clipboard", "--observe"], &[("PATH", &path)]);
    assert_eq!(snap(&core.socket(), "clipboard")["state"], "off");

    let mut ui = core.client(Role::Ui);
    set_shown(&mut ui, &["clipboard"]);
    rows_are_read_with_a_thumbnail(&core);

    set_shown(&mut ui, &[]);
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "clipboard.items") == json!([])
    });
    set_shown(&mut ui, &["clipboard"]);
    first_thumbnail_arrives(&core);
    for verb in ["clipboard.paste", "clipboard.copy", "clipboard.delete"] {
        let refused = ui.call(verb, json!({"id": "1"})).unwrap().unwrap_err();
        assert_eq!(refused.code, "denied", "{verb}");
    }
    second_open_reads_again_but_thumbnails_from_cache(
        &fs::read_to_string(bin.join("calls")).unwrap(),
    );
    drop(core);
    fs::remove_dir_all(&bin).ok();
}

fn wl_copy_and_wtype_since(bin: &Path, from: usize) -> (Vec<String>, usize) {
    let calls = calls(bin);
    let copies = calls[from..]
        .iter()
        .filter(|c| c.starts_with("wl-copy") || c.starts_with("cliphist decode"))
        .cloned()
        .collect();
    let presses = calls[from..]
        .iter()
        .filter(|c| c.starts_with("wtype"))
        .count();
    (copies, presses)
}

#[test]
fn paste_copies_the_item_then_presses_ctrl_v() {
    let bin = scratch("act");
    logging_script(&bin, "cliphist", FAKE_CLIPHIST);
    logging_script(&bin, "ffmpeg", FAKE_FFMPEG);
    let copied = bin.join("copied");
    logging_script(&bin, "wl-copy", &format!("cat > {}\n", copied.display()));
    logging_script(&bin, "wtype", "");
    let path = format!("{}:{}", bin.display(), env::var("PATH").unwrap_or_default());
    let core = Core::start_with(&["--modules", "clipboard"], &[("PATH", &path)]);
    let mut ui = core.client(Role::Ui);
    set_shown(&mut ui, &["clipboard"]);
    rows_are_read_with_a_thumbnail(&core);
    set_shown(&mut ui, &[]);
    let from = calls(&bin).len();

    let asked = Instant::now();
    ui.call("clipboard.paste", json!({"id": "3"}))
        .unwrap()
        .unwrap();
    assert!(asked.elapsed() >= Duration::from_millis(120));
    assert_eq!(
        wl_copy_and_wtype_since(&bin, from),
        (
            vec![
                "cliphist decode 3".to_string(),
                "wl-copy --type image/png".into()
            ],
            1
        )
    );
    assert_eq!(calls(&bin).last().unwrap(), "wtype -M ctrl -k v -m ctrl");
    assert_eq!(fs::read_to_string(&copied).unwrap(), "PNG");

    ui.call("clipboard.copy", json!({"id": "1"}))
        .unwrap()
        .unwrap();
    let (copies, presses) = wl_copy_and_wtype_since(&bin, from);
    assert_eq!(copies[2..], ["cliphist decode 1", "wl-copy "]);
    assert_eq!(presses, 1);
    let gone = ui.call("clipboard.paste", json!({"id": "9"})).unwrap();
    assert_eq!(gone.unwrap_err().code, "not_found");
    drop(core);
    fs::remove_dir_all(&bin).ok();
}

#[test]
fn delete_drops_the_item_and_text_is_copied_as_given() {
    let bin = scratch("delete");
    let deleted = bin.join("deleted");
    let cliphist = FAKE_CLIPHIST.replace(
        "esac",
        &format!("  delete) cat > {} ;;\nesac", deleted.display()),
    );
    logging_script(&bin, "cliphist", &cliphist);
    logging_script(&bin, "ffmpeg", FAKE_FFMPEG);
    wl_copy_logging_its_text(&bin);
    let path = format!("{}:{}", bin.display(), env::var("PATH").unwrap_or_default());
    let core = Core::start_with(&["--modules", "clipboard"], &[("PATH", &path)]);
    let mut ui = core.client(Role::Ui);
    set_shown(&mut ui, &["clipboard"]);
    rows_are_read_with_a_thumbnail(&core);

    ui.call("clipboard.delete", json!({"id": "2"}))
        .unwrap()
        .unwrap();
    assert_eq!(fs::read_to_string(&deleted).unwrap(), "2\t #aabbcc ");
    assert_eq!(snap(&core.socket(), "clipboard")["total"], 2);
    let ids: Vec<String> = snap(&core.socket(), "clipboard.items")
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(ids, ["3", "1"]);
    let gone = ui.call("clipboard.delete", json!({"id": "2"})).unwrap();
    assert_eq!(gone.unwrap_err().code, "not_found");

    ui.call("clipboard.copy", json!({"text": "invite: x/y?z=1"}))
        .unwrap()
        .unwrap();
    assert_eq!(
        calls(&bin).last().unwrap(),
        "wl-copy --type text/plain invite: x/y?z=1"
    );
    drop(core);
    fs::remove_dir_all(&bin).ok();
}

#[test]
fn a_text_longer_than_a_program_argument_may_be_is_copied_whole() {
    let bin = scratch("long");
    let copied = bin.join("copied");
    logging_script(&bin, "wl-copy", &format!("cat > {}\n", copied.display()));
    let path = format!("{}:{}", bin.display(), env::var("PATH").unwrap_or_default());
    let core = Core::start_with(&["--modules", "clipboard"], &[("PATH", &path)]);
    let mut ui = core.client(Role::Ui);
    let text = "/home/alice/notes\n".repeat(20_000);
    ui.call("clipboard.copy", json!({"text": text}))
        .unwrap()
        .unwrap();
    let copied_whole = fs::read_to_string(&copied).unwrap() == text;
    assert!(copied_whole);
    drop(core);
    fs::remove_dir_all(&bin).ok();
}

const LISTING_CLIPHIST: &str = "case \"$1\" in
  -preview-width) cat \"$(dirname \"$0\")/listing\" ;;
  decode) printf 'PNG' ;;
esac
";

#[test]
fn a_copy_from_elsewhere_shows_while_open() {
    let bin = scratch("live");
    let users_cache = scratch("live-cache");
    let history = users_cache.join("cliphist");
    fs::create_dir_all(&history).unwrap();
    fs::write(
        bin.join("listing"),
        "2\t[[ binary data 1 KiB png 10x10 ]]\n1\thello\n",
    )
    .unwrap();
    logging_script(&bin, "cliphist", LISTING_CLIPHIST);
    logging_script(&bin, "ffmpeg", FAKE_FFMPEG);
    let path = format!("{}:{}", bin.display(), env::var("PATH").unwrap_or_default());
    let cache = users_cache.to_string_lossy().into_owned();
    let core = Core::start_with(
        &["--modules", "clipboard", "--observe"],
        &[("PATH", &path), ("XDG_CACHE_HOME", &cache)],
    );
    let mut ui = core.client(Role::Ui);
    set_shown(&mut ui, &["clipboard"]);
    first_thumbnail_arrives(&core);
    assert_eq!(snap(&core.socket(), "clipboard")["total"], 2);

    fs::write(
        bin.join("listing"),
        "3\t[[ binary data 2 KiB png 20x20 ]]\n2\t[[ binary data 1 KiB png 10x10 ]]\n1\thello\n",
    )
    .unwrap();
    fs::write(history.join("db"), "stored").unwrap();
    eventually(Duration::from_secs(3), || {
        let rows = snap(&core.socket(), "clipboard.items");
        rows[0]["id"] == "3" && rows[0]["thumb"].is_string() && rows[1]["thumb"].is_string()
    });
    assert_eq!(snap(&core.socket(), "clipboard")["state"], "ready");
    let calls = fs::read_to_string(bin.join("calls")).unwrap();
    assert_eq!(calls.matches("cliphist decode 2").count(), 1, "{calls}");
    assert_eq!(calls.matches("cliphist decode 3").count(), 1, "{calls}");

    set_shown(&mut ui, &[]);
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "clipboard")["state"] == "off"
    });
    let lists = |calls: &str| calls.matches("cliphist -preview-width 400 list").count();
    let before = lists(&fs::read_to_string(bin.join("calls")).unwrap());
    fs::write(history.join("db"), "stored again").unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        lists(&fs::read_to_string(bin.join("calls")).unwrap()),
        before
    );
    drop(core);
    fs::remove_dir_all(&bin).ok();
    fs::remove_dir_all(&users_cache).ok();
}

const TWO_PICTURES: &str =
    "2\t[[ binary data 2 KiB png 20x20 ]]\n1\t[[ binary data 1 KiB png 10x10 ]]\n";

fn row_publishes(ui: &mut Client, quiet: Duration) -> Vec<Vec<ListOp>> {
    let mut publishes = Vec::new();
    while let Some(msg) = ui.recv_timeout(quiet).unwrap() {
        if let FromCore::List { topic, ops, .. } = msg
            && topic == "clipboard.items"
        {
            publishes.push(ops.into_owned());
        }
    }
    publishes
}

#[test]
fn cached_thumbnails_come_with_the_rows_in_one_publish() {
    let bin = scratch("cached");
    fs::write(bin.join("listing"), TWO_PICTURES).unwrap();
    logging_script(&bin, "cliphist", LISTING_CLIPHIST);
    logging_script(&bin, "ffmpeg", FAKE_FFMPEG);
    let path = format!("{}:{}", bin.display(), env::var("PATH").unwrap_or_default());
    let core = Core::start_with(&["--modules", "clipboard", "--observe"], &[("PATH", &path)]);
    let mut ui = core.client(Role::Ui);
    set_shown(&mut ui, &["clipboard"]);
    eventually(Duration::from_secs(3), || {
        let rows = snap(&core.socket(), "clipboard.items");
        rows[0]["thumb"].is_string() && rows[1]["thumb"].is_string()
    });
    set_shown(&mut ui, &[]);
    ui.sub(&["clipboard.items"]).unwrap().unwrap();
    row_publishes(&mut ui, Duration::from_millis(300));

    set_shown(&mut ui, &["clipboard"]);
    let publishes = row_publishes(&mut ui, Duration::from_millis(500));
    assert_eq!(publishes.len(), 1, "{publishes:?}");
    let [ListOp::Insert { rows, .. }] = publishes[0].as_slice() else {
        panic!("{publishes:?}");
    };
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|row| row["thumb"].is_string()), "{rows:?}");
    drop(core);
    fs::remove_dir_all(&bin).ok();
}

#[test]
fn an_item_deleted_while_its_picture_is_drawn_stays_gone() {
    let bin = scratch("deleted-while-drawn");
    fs::write(bin.join("listing"), TWO_PICTURES).unwrap();
    logging_script(&bin, "cliphist", LISTING_CLIPHIST);
    logging_script(
        &bin,
        "ffmpeg",
        "cat > /dev/null\nsleep 0.3\nprintf 'THUMB'\n",
    );
    let path = format!("{}:{}", bin.display(), env::var("PATH").unwrap_or_default());
    let core = Core::start_with(&["--modules", "clipboard"], &[("PATH", &path)]);
    let mut ui = core.client(Role::Ui);
    set_shown(&mut ui, &["clipboard"]);
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "clipboard")["state"] == "ready"
    });
    ui.call("clipboard.delete", json!({"id": "2"}))
        .unwrap()
        .unwrap();
    first_thumbnail_arrives(&core);
    let rows = snap(&core.socket(), "clipboard.items");
    assert_eq!(rows.as_array().unwrap().len(), 1, "{rows}");
    assert_eq!(rows[0]["id"], "1");
    drop(core);
    fs::remove_dir_all(&bin).ok();
}
