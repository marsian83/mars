mod repair;
mod screens;
mod typing;
mod wifi;

use std::collections::HashMap;
use std::mem;

use jiff::Timestamp;
use jiff::tz::Offset;
use jiff::tz::TimeZone;
use mars_install_proto::EngineMsg;
use mars_install_proto::PROTO;
use mars_install_proto::ZoneNames;
use mars_places::plain_name;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use serde_json::Value;
use serde_json::json;

use crate::app::Effect;
use crate::app::Flow;
use crate::catalog::Catalog;
use crate::catalog::Keyboard;
use crate::catalog::Place;
use crate::catalog::Theme;
use crate::catalog::Zone;
use crate::draw;
use crate::input::Key;
use crate::look::Look;
use crate::words::LANGUAGES;

const WIDTH: u16 = 80;
const HEIGHT: u16 = 24;
const WINDOWS_LAPTOP: &str = include_str!("../../../fixtures/windows-11-laptop.json");
const BLANK_DISK: &str = include_str!("../../../fixtures/blank-512gb-nvme.json");
pub(super) const RECOVERY_KEY: &str =
    "hvnrjfeb-dkcultgi-rbnvhcdf-ltjeuigk-fdhcvnbr-kgtliejd-bvncfhrd-uitkljge";

fn keyboard(id: &str, name: &str, short: &str, keymap: &str) -> Keyboard {
    let (layout, variant) = id.split_once('+').unwrap_or((id, ""));
    Keyboard {
        id: id.to_owned(),
        layout: layout.to_owned(),
        variant: variant.to_owned(),
        keymap: keymap.to_owned(),
        starts_as_us: false,
        name: name.to_owned(),
        short: short.to_owned(),
    }
}

fn zone(id: &str, country: &str, hours: i8) -> Zone {
    Zone {
        place: Place {
            id: id.to_owned(),
            city: id.rsplit('/').next().unwrap().replace('_', " "),
            country: country.to_owned(),
        },
        names: ZoneNames {
            countries: vec![plain_name(country)],
            cities: vec![plain_name(id)],
            ..ZoneNames::default()
        },
        tz: TimeZone::fixed(Offset::constant(hours)),
    }
}

fn catalog() -> Catalog {
    Catalog {
        keyboards: vec![
            keyboard("us", "English (US)", "US", "us"),
            keyboard(
                "us+intl",
                "English (US, intl., with dead keys)",
                "US",
                "us-acentos",
            ),
            keyboard("gb", "English (UK)", "GB", "uk"),
            keyboard("de", "German", "DE", "de-latin1"),
            keyboard(
                "de+nodeadkeys",
                "German (no dead keys)",
                "DE",
                "de-latin1-nodeadkeys",
            ),
        ],
        zones: vec![
            zone("America/New_York", "United States", -5),
            zone("America/Chicago", "United States", -6),
            zone("Europe/Berlin", "Germany", 1),
            zone("UTC", "", 0),
        ],
        languages: LANGUAGES.to_vec(),
        themes: vec![
            Theme {
                id: "mars".to_owned(),
                name: "Mars".to_owned(),
            },
            Theme {
                id: "nord".to_owned(),
                name: "Nord".to_owned(),
            },
        ],
        countries: HashMap::new(),
        live_zone: None,
        wifi: false,
    }
}

fn wall() -> Timestamp {
    "2026-12-08T13:05:00Z".parse().unwrap()
}

pub(super) fn state(phase: &str) -> Value {
    json!({"t": "state", "state": {
        "phase": phase, "steps": {}, "answers": {}, "needs": [],
        "disk_effect": {"t": "untouched"}, "can_cancel": true, "critical": false,
        "finish_pressed": false, "medium": "passed", "shrink_checks": {},
        "passphrase_same_as_login": false, "answer_values": {}
    }})
}

pub(super) struct Rig {
    pub(super) flow: Flow,
    pub(super) sent: Vec<Value>,
}

impl Rig {
    pub(super) fn connected() -> Self {
        let mut rig = Self {
            flow: Flow::new(catalog(), wall()),
            sent: Vec::new(),
        };
        rig.flow.connected();
        let hello = rig.take_sent().remove(0);
        assert_eq!(
            hello,
            json!({"id": 1, "t": "hello", "proto": PROTO, "role": "text"})
        );
        rig.hear(json!({"t": "reply", "id": 1}));
        rig
    }

    pub(super) fn on(fixture: &str) -> Self {
        let mut rig = Self::connected();
        rig.hear(json!({"t": "control", "yours": true}));
        rig.hear(state("scanning"));
        let machine: Value = serde_json::from_str(fixture).unwrap();
        rig.hear(json!({"t": "scan", "machine": machine["machine"]}));
        rig
    }

    pub(super) fn windows_laptop() -> Self {
        Self::on(WINDOWS_LAPTOP)
    }

    pub(super) fn blank_disk() -> Self {
        Self::on(BLANK_DISK)
    }

    pub(super) fn hear(&mut self, msg: Value) {
        let msg: EngineMsg = serde_json::from_value(msg).unwrap();
        self.flow.hear(msg);
    }

    pub(super) fn press(&mut self, key: &Key) {
        self.flow.press(key);
    }

    pub(super) fn type_text(&mut self, text: &str) {
        for typed in text.chars() {
            self.flow.press(&Key::Char(typed));
        }
    }

    pub(super) fn take_sent(&mut self) -> Vec<Value> {
        for effect in self.flow.take_effects() {
            match effect {
                Effect::Send(msg) => self.sent.push(serde_json::to_value(&msg).unwrap()),
                Effect::Wifi(_) | Effect::Quit => {}
            }
        }
        mem::take(&mut self.sent)
    }

    pub(super) fn suggest(&mut self, username: &str, hostname: &str) -> Value {
        let asked = self
            .take_sent()
            .into_iter()
            .rev()
            .find(|sent| sent["t"] == "suggest_names")
            .expect("names were asked for");
        self.hear(json!({"t": "suggested_names", "id": asked["id"],
                         "username": username, "hostname": hostname}));
        asked
    }

    pub(super) fn last_sent(&mut self) -> Value {
        self.take_sent().pop().expect("something was sent")
    }

    pub(super) fn accept(&mut self) -> Value {
        let sent = self.last_sent();
        self.hear(json!({"t": "reply", "id": sent["id"]}));
        sent
    }

    pub(super) fn screen(&self, look: Look) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(WIDTH, HEIGHT)).unwrap();
        let page = self.flow.page();
        terminal
            .draw(|frame| {
                let area = frame.area();
                draw::render(&page, area, frame.buffer_mut(), look);
            })
            .unwrap();
        terminal
            .backend()
            .buffer()
            .content
            .chunks(usize::from(WIDTH))
            .map(|row| {
                row.iter()
                    .map(ratatui::buffer::Cell::symbol)
                    .collect::<String>()
            })
            .collect()
    }

    pub(super) fn text(&self) -> String {
        self.screen(Look::FULL)
            .iter()
            .map(|row| row.trim())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

pub(super) fn plan(word: &str, bitlocker: bool) -> Value {
    let laptop: Value = serde_json::from_str(WINDOWS_LAPTOP).unwrap();
    let disk = &laptop["machine"]["disks"][0];
    let ack = if bitlocker {
        json!({"volumes": ["/dev/nvme0n1p3"]})
    } else {
        Value::Null
    };
    json!({"t": "plan", "plan_id": 7, "bitlocker_ack": ack, "plan": {
        "disk": disk["id"], "path": disk["path"], "model": disk["model"],
        "size_bytes": disk["size_bytes"], "typed_word": word, "encrypt": true,
        "partitions": [{"number": 5, "role": "root", "start_bytes": 0,
                        "size_bytes": 1_000_000_000_000_u64, "type_guid": "root", "name": "mars",
                        "partuuid": "p5", "no_auto": false}],
        "esp_volume_id": "ABCD-1234", "luks_uuid": null, "signature": null,
        "lost": disk["partitions"], "digest": "f00d"
    }})
}

pub(super) fn at_confirm(bitlocker: bool) -> Rig {
    at_confirm_of(plan("ERASE", bitlocker))
}

pub(super) fn at_confirm_of(plan: Value) -> Rig {
    let mut rig = Rig::windows_laptop();
    rig.press(&Key::Enter);
    rig.accept();
    rig.press(&Key::Enter);
    let sent = rig.last_sent();
    rig.hear(plan);
    rig.hear(json!({"t": "reply", "id": sent["id"]}));
    rig
}

pub(super) fn at_keyboard() -> Rig {
    let mut rig = at_confirm(false);
    rig.type_text("ERASE");
    rig.press(&Key::Enter);
    rig.accept();
    rig.hear(state("asking"));
    rig
}

pub(super) fn at_account() -> Rig {
    let mut rig = at_keyboard();
    rig.press(&Key::Enter);
    rig.accept();
    rig
}

pub(super) fn at_passphrase() -> Rig {
    let mut rig = at_account();
    rig.type_text("Alice Example");
    rig.suggest("alice", "alice-mars");
    rig.press(&Key::Tab);
    rig.press(&Key::Tab);
    rig.type_text("pw");
    rig.press(&Key::Tab);
    rig.type_text("pw");
    rig.press(&Key::Enter);
    rig.accept();
    rig.accept();
    rig
}

pub(super) fn at_recovery() -> Rig {
    let mut rig = at_passphrase();
    let check = rig.last_sent();
    rig.hear(
        json!({"t": "passphrase_strength", "id": check["id"], "score": 3, "weak": false,
                    "feedback": [], "untypable": []}),
    );
    rig.press(&Key::Enter);
    rig.accept();
    rig
}

pub(super) fn at_zone() -> Rig {
    let mut rig = at_recovery();
    rig.hear(json!({"t": "recovery_key", "key": RECOVERY_KEY}));
    rig.hear(json!({"t": "state_patch", "patch": {"needs": [{"need": "recovery_key_saved"}]}}));
    rig.press(&Key::Char(' '));
    rig.press(&Key::Enter);
    rig.accept();
    rig
}

pub(super) fn secure_boot_on() -> Value {
    let mut laptop: Value = serde_json::from_str(WINDOWS_LAPTOP).unwrap();
    laptop["machine"]["secure_boot"] = json!(true);
    json!({"t": "scan", "machine": laptop["machine"]})
}

pub(super) fn at_review() -> Rig {
    let mut rig = at_zone();
    rig.press(&Key::Enter);
    rig.accept();
    rig.press(&Key::Enter);
    rig.accept();
    rig
}
