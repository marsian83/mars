#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use common::Core;
use common::demo::{Follow, Setup};
use mars_core_proto::Role;
use serde_json::{Value, json};

const ACCOUNTS: &str = "inbox.accounts";

struct Sandbox {
    dir: PathBuf,
}

impl Sandbox {
    fn new(tag: &str) -> Sandbox {
        let dir =
            std::env::temp_dir().join(format!("mars-core-inbox-{tag}-{}", std::process::id()));
        common::remove_dir_if_present(&dir);
        fs::create_dir_all(dir.join("bin")).unwrap();
        fs::create_dir_all(dir.join("prefix/bin")).unwrap();
        fs::write(dir.join("prefix/bin/mars-inbox"), "").unwrap();
        let sandbox = Sandbox { dir };
        sandbox.fake("systemctl", "echo \"$@\" >> \"$D/systemctl.log\"\n[ -e \"$D/fail\" ] && [ \"$2\" = enable ] && exit 1\nexit 0");
        sandbox
    }

    fn fake(&self, name: &str, body: &str) {
        let script = format!("#!/bin/sh\nD={}\n{body}\n", self.dir.display());
        let path = self.dir.join("bin").join(name);
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn text(&self, name: &str) -> String {
        fs::read_to_string(self.dir.join(name)).unwrap_or_default()
    }

    fn core(&self, setup: &Setup) -> Core {
        let path = format!(
            "{}:{}",
            self.dir.join("bin").display(),
            std::env::var("PATH").unwrap()
        );
        let home = self.dir.join("home");
        let prefix = self.dir.join("prefix");
        Core::start_with(
            &["--modules", "inbox"],
            &[
                ("DBUS_SESSION_BUS_ADDRESS", setup.bus.address.as_str()),
                ("PATH", path.as_str()),
                ("HOME", home.to_str().unwrap()),
                ("MARS_PREFIX", prefix.to_str().unwrap()),
            ],
        )
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        common::remove_dir_if_present(&self.dir);
    }
}

fn account<'a>(accounts: &'a Value, name: &str) -> &'a Value {
    accounts["accounts"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["name"] == name))
        .unwrap_or(&Value::Null)
}

fn addable_units(accounts: &Value) -> Vec<&str> {
    accounts["addable"]
        .as_array()
        .map(|rows| rows.iter().filter_map(|r| r["unit"].as_str()).collect())
        .unwrap_or_default()
}

fn the_page_follows_the_daemons(ui: &mut Follow, setup: &Setup) {
    ui.until(5, "accounts", |f| {
        account(&f.get(ACCOUNTS), "Demo")["word"] == "Connected"
    });
    let page = ui.get(ACCOUNTS);
    assert_eq!(page["installed"], true);
    let demo = account(&page, "Demo");
    assert_eq!(
        (
            demo["sub"].as_str(),
            demo["trail"].as_str(),
            demo["ask"].as_str()
        ),
        (Some("+00 demo"), Some("Remove…"), Some(""))
    );
    assert_eq!(demo["linked_by_phone"], true);
    assert_eq!(
        addable_units(&page),
        ["whatsapp", "telegram", "gmail", "slack"]
    );
    setup.demo_does("pair");
    ui.until(5, "a code to scan", |f| {
        let row = account(&f.get(ACCOUNTS), "Demo").clone();
        row["ask"] == "scan" && row["qr"].as_array().is_some_and(|rows| !rows.is_empty())
    });
    let scan = account(&ui.get(ACCOUNTS), "Demo").clone();
    assert_eq!(
        (
            scan["word"].as_str(),
            scan["trail"].as_str(),
            scan["steps"].as_array().map(Vec::len)
        ),
        (Some("Waiting for a scan"), Some(""), Some(3))
    );
    setup.demo_does("connect");
    ui.until(5, "connected again", |f| {
        account(&f.get(ACCOUNTS), "Demo")["ask"] == ""
    });
}

fn adding_runs_systemctl_and_a_failure_is_said(ui: &mut Follow, sandbox: &Sandbox) {
    ui.client
        .call("inbox.account_add", json!({"unit": "telegram"}))
        .unwrap()
        .unwrap();
    assert_eq!(
        sandbox.text("systemctl.log"),
        "--user reset-failed mars-inbox@telegram.service\n--user enable --now mars-inbox@telegram.service\n"
    );
    ui.until(5, "start settled", |f| {
        let page = f.get(ACCOUNTS);
        let row = page["addable"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["unit"] == "telegram")
            .cloned()
            .unwrap();
        row["adding"] == true
    });
    fs::write(sandbox.dir.join("fail"), "").unwrap();
    ui.client
        .call("inbox.account_add", json!({"unit": "whatsapp"}))
        .unwrap()
        .unwrap_err();
    ui.until(5, "failure said", |f| {
        f.get(ACCOUNTS)["addable"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| {
                r["unit"] == "whatsapp"
                    && r["sub"] == "Couldn't start it. Try again."
                    && r["error"] == true
            })
    });
}

fn removing_disables_the_unit(ui: &mut Follow, sandbox: &Sandbox) {
    ui.client
        .call("inbox.account_remove", json!({"name": "Demo"}))
        .unwrap()
        .unwrap();
    assert!(
        sandbox
            .text("systemctl.log")
            .ends_with("--user disable --now mars-inbox@demo.service\n")
    );
}

#[test]
fn the_accounts_page_follows_and_acts() {
    let setup = Setup::start();
    let sandbox = Sandbox::new("accounts");
    let core = sandbox.core(&setup);
    let mut ui = Follow::new(&core, Role::Ui, &[ACCOUNTS]);
    the_page_follows_the_daemons(&mut ui, &setup);
    adding_runs_systemctl_and_a_failure_is_said(&mut ui, &sandbox);
    removing_disables_the_unit(&mut ui, &sandbox);
}
