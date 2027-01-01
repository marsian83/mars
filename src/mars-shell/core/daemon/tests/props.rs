#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use common::Core;
use common::files::Watcher;
use mars_core_proto::{Role, topic};
use serde_json::json;

const WITHIN: Duration = Duration::from_secs(5);

fn folder(name: &str) -> std::path::PathBuf {
    let path = env::temp_dir().join(format!("mars-core-props-{}-{name}", std::process::id()));
    fs::remove_dir_all(&path).ok();
    fs::create_dir_all(&path).unwrap();
    path
}

#[test]
fn an_observing_core_answers_details_and_sizes_but_refuses_every_change() {
    let root = folder("observe");
    let file = root.join("a.txt");
    fs::write(&file, "hello").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    let core = Core::start(&["--modules", "props", "--observe"]);
    let mut client = core.client(Role::Ui);
    let details = client
        .call("props.details", json!({"paths": [file]}))
        .unwrap()
        .unwrap();
    assert_eq!(details["details"][0]["mode"], "0644");
    assert_eq!(details["details"][0]["mine"], true);

    for (verb, args) in [
        (
            "props.permissions",
            json!({"paths": [file], "mode": "0600"}),
        ),
        (
            "props.permissions",
            json!({"paths": [file], "set": {"who": "all", "level": "write"}}),
        ),
    ] {
        let refused = client.call(verb, args).unwrap().unwrap_err();
        assert_eq!(refused.code, "denied", "{verb}");
    }
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o644
    );

    let mut watcher = Watcher::new(&core, Role::Ui);
    let size = topic::join("props.size", &[root.to_str().unwrap()]);
    watcher.follow(&size);
    let measured = watcher.until(&size, WITHIN, |state| state["done"] == true);
    assert_eq!(measured["files"], 1);
    assert_eq!(measured["bytes"], 5);
    fs::remove_dir_all(&root).ok();
}

#[test]
fn names_that_are_not_utf8_are_described_and_measured_by_their_wire_paths() {
    let root = folder("bytes");
    let odd = format!("\0{}/caf%E9.txt", root.display());
    let plain = format!("{}/plain.txt", root.display());
    fs::write(root.join(OsStr::from_bytes(b"caf\xe9.txt")), "hello").unwrap();
    fs::write(&plain, "hi").unwrap();
    let gone = format!("\0{}/gone%E9.txt", root.display());
    let core = Core::start(&["--modules", "props", "--observe"]);
    let mut client = core.client(Role::Ui);
    let details = client
        .call("props.details", json!({"paths": [odd, plain, gone]}))
        .unwrap()
        .unwrap();
    let details = &details["details"];
    assert_eq!(details[0]["path"], json!(odd));
    assert_eq!(details[0]["kind"], "file");
    assert_eq!(details[1]["path"], json!(plain));
    assert_eq!(details[2]["path"], json!(gone));
    assert_eq!(details[2]["error"], "not_found");

    let mut watcher = Watcher::new(&core, Role::Ui);
    for (paths, files, bytes) in [
        (vec![odd.as_str()], 1, 5),
        (vec![odd.as_str(), plain.as_str()], 2, 7),
        (vec![plain.as_str(), odd.as_str()], 2, 7),
    ] {
        let size = topic::join("props.size", &[&paths.join("\0")]);
        watcher.follow(&size);
        let measured = watcher.until(&size, WITHIN, |state| state["done"] == true);
        assert_eq!(measured["files"], files, "{paths:?}");
        assert_eq!(measured["bytes"], bytes, "{paths:?}");
    }
    fs::remove_dir_all(&root).ok();
}
