#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::collections::HashMap;
use std::env;
use std::fs;
use std::future;
use std::path::PathBuf;
use std::process;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use common::{Bus, BusKind, Core, DEAD_BUS, remove_dir_if_present};
use mars_core_proto::Role;
use serde_json::{Value, json};
use tokio::runtime::Runtime;
use zbus::Connection;
use zbus::zvariant::{OwnedObjectPath, Value as BusValue};

const FILES: [(&str, &str); 7] = [
    ("sys/class/dmi/id/chassis_type", "10\n"),
    ("sys/class/dmi/id/product_family", "Aurora Book 14\n"),
    ("sys/class/dmi/id/product_name", "AB14X\n"),
    ("sys/class/dmi/id/bios_version", "P06.350\n"),
    ("sys/class/dmi/id/bios_date", "07/24/2025\n"),
    ("etc/machine-info", "PRETTY_HOSTNAME=\"Alice’s Laptop\"\n"),
    (
        "etc/passwd",
        "alice:x:1000:1000:Alice Example:/home/alice:/bin/zsh\n",
    ),
];

type BusObjects =
    HashMap<OwnedObjectPath, HashMap<&'static str, HashMap<&'static str, BusValue<'static>>>>;

struct Networks {
    name: &'static str,
    answers: Arc<AtomicBool>,
}

#[zbus::interface(name = "org.freedesktop.DBus.ObjectManager")]
impl Networks {
    async fn get_managed_objects(&self) -> BusObjects {
        if !self.answers.load(Ordering::SeqCst) {
            future::pending::<()>().await;
        }
        let properties = HashMap::from([("Name", BusValue::from(self.name))]);
        HashMap::from([(
            OwnedObjectPath::try_from("/network/1").unwrap(),
            HashMap::from([("net.connman.iwd.KnownNetwork", properties)]),
        )])
    }
}

struct Iwd {
    answers: Arc<AtomicBool>,
    _connection: Connection,
    _runtime: Runtime,
}

impl Iwd {
    fn not_answering_yet(bus: &Bus, network: &'static str) -> Iwd {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let answers = Arc::new(AtomicBool::new(false));
        let networks = Networks {
            name: network,
            answers: Arc::clone(&answers),
        };
        let connection = runtime.block_on(async {
            zbus::connection::Builder::address(bus.address.as_str())
                .unwrap()
                .serve_at("/", networks)
                .unwrap()
                .name("net.connman.iwd")
                .unwrap()
                .build()
                .await
                .unwrap()
        });
        Iwd {
            answers,
            _connection: connection,
            _runtime: runtime,
        }
    }

    fn answer_from_now_on(&self) {
        self.answers.store(true, Ordering::SeqCst);
    }
}

struct Computer {
    root: PathBuf,
    core: Core,
}

impl Computer {
    fn start(test: &str, args: &[&str]) -> Computer {
        Computer::start_on_bus(DEAD_BUS, test, args)
    }

    fn start_on_bus(system_bus: &str, test: &str, args: &[&str]) -> Computer {
        let root = env::temp_dir().join(format!("mars-about-{test}-{}", process::id()));
        for (file, text) in FILES {
            let file = root.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        let core = Core::start_with(
            &[&["--modules", "about"], args].concat(),
            &[
                ("MARS_SYSROOT", root.to_str().unwrap()),
                ("DBUS_SYSTEM_BUS_ADDRESS", system_bus),
            ],
        );
        Computer { root, core }
    }

    fn ask(&self, verb: &str, args: Value) -> Result<Value, String> {
        self.core
            .client(Role::Ctl)
            .call(verb, args)
            .unwrap()
            .map_err(|error| error.code)
    }
}

impl Drop for Computer {
    fn drop(&mut self) {
        remove_dir_if_present(&self.root);
    }
}

#[test]
fn the_page_is_told_the_name_the_model_and_its_firmware() {
    let computer = Computer::start("read", &[]);
    let facts = computer.ask("about.read", json!({})).unwrap();
    assert_eq!(facts["name"], "Alice’s Laptop");
    assert_eq!(
        facts["device"],
        json!({"name": "Aurora Book 14", "is_board": false})
    );
    assert_eq!(
        facts["firmware"],
        json!({"version": "P06.350", "month": "2025-07"})
    );
    for number in [
        "/memory_bytes",
        "/disk/total",
        "/disk/free",
        "/processor/cores",
    ] {
        assert!(facts.pointer(number).unwrap().is_u64(), "{number}");
    }
    assert!(facts["graphics"].is_array() && facts["mars"]["version"].is_string());
}

#[test]
fn a_core_that_only_watches_neither_renames_nor_saves() {
    let computer = Computer::start("watching", &["--observe"]);
    let renamed = computer.ask("about.rename", json!({"name": "Study Desk"}));
    let saved = computer.ask("about.report_save", json!({"text": "a report"}));
    assert_eq!(renamed.unwrap_err(), "denied");
    assert_eq!(saved.unwrap_err(), "denied");
}

#[test]
fn what_a_person_writes_is_cleaned_and_joined_with_what_they_kept() {
    let computer = Computer::start("text", &[]);
    let report = computer
        .ask(
            "about.report_text",
            json!({"said": " Alice Example lost sound on 192.0.2.7 ", "computer": "Aurora Book 14"}),
        )
        .unwrap();
    assert_eq!(
        report["text"],
        "What happened\n<name> lost sound on <ip>\n\nThis computer\nAurora Book 14"
    );
    assert!(
        report["link"]
            .as_str()
            .unwrap()
            .starts_with("https://github.com/")
    );
    let refused = computer.ask("about.report_text", json!({"computer": "Aurora Book 14"}));
    assert_eq!(refused.unwrap_err(), "bad_request");
}

#[test]
fn a_network_iwd_named_too_late_is_hidden_from_the_next_text_on() {
    let bus = Bus::start(BusKind::System);
    let iwd = Iwd::not_answering_yet(&bus, "Corner Cafe 5G");
    let computer = Computer::start_on_bus(&bus.address, "late", &[]);
    let request = json!({"said": "Corner Cafe 5G drops", "errors": "1×  iwd: lost Corner Cafe 5G"});
    let before = computer.ask("about.report_text", request.clone()).unwrap();
    assert!(before["text"].as_str().unwrap().contains("Corner Cafe 5G"));
    iwd.answer_from_now_on();
    let after = computer.ask("about.report_text", request).unwrap();
    let text = after["text"].as_str().unwrap();
    assert!(text.contains("<wifi> drops"), "{text}");
    assert!(text.contains("iwd: lost <wifi>"), "{text}");
}
