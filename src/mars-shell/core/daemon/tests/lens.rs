#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::path::PathBuf;

use common::Core;
use mars_core_proto::Role;
use serde_json::json;

fn tiny_screen(name: &str) -> PathBuf {
    let path =
        std::env::temp_dir().join(format!("mars-core-lens-{}-{name}.ppm", std::process::id()));
    let mut ppm = b"P6\n2 2\n255\n".to_vec();
    ppm.extend([0_u8; 12]);
    std::fs::write(&path, ppm).unwrap();
    path
}

#[test]
fn only_the_shell_opens_lens_so_no_other_client_gets_the_screen() {
    let screen = tiny_screen("open");
    let core = Core::start_with(
        &["--modules", "lens"],
        &[("MARS_CORE_LENS_PICTURE", screen.to_str().unwrap())],
    );
    let mut other = core.client(Role::Ctl);
    let refused = other.call("lens.open", json!({})).unwrap().unwrap_err();
    assert_eq!(refused.code, "denied", "{refused:?}");
    let mut shell = core.client(Role::Ui);
    let shot = shell.call("lens.open", json!({})).unwrap().unwrap();
    assert_eq!(
        (shot["width"].as_f64(), shot["height"].as_f64()),
        (Some(2.0), Some(2.0))
    );
    shell.call("lens.close", json!({})).unwrap().unwrap();
    std::fs::remove_file(&screen).unwrap();
}

#[test]
fn a_picture_no_file_holds_is_refused_and_a_blank_one_has_no_words() {
    let core = Core::start_with(&["--modules", "lens"], &[]);
    let mut browser = core.client(Role::Ctl);
    let missing = json!({"path": "/nonexistent.ppm"});
    let refused = browser.call("lens.read_picture", missing).unwrap();
    assert_eq!(refused.unwrap_err().code, "failed");
    let endless = json!({"path": "/dev/zero"});
    let refused = browser.call("lens.read_picture", endless).unwrap();
    assert_eq!(refused.unwrap_err().code, "bad_request");
    let blank = tiny_screen("blank");
    let read = browser
        .call("lens.read_picture", json!({"path": blank}))
        .unwrap();
    assert_eq!(read.unwrap(), json!({"text": ""}));
    std::fs::remove_file(&blank).unwrap();
}
