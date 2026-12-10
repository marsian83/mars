use std::collections::BTreeMap;

use serde_json::Value;
use serde_json::json;

use super::*;
use crate::effect::DiskChange;
use crate::effect::DiskEffect;
use crate::log_target::LogFs;
use crate::scan::Region;

fn request_round_trip(wire: &Value) -> ClientMsg {
    let msg: ClientMsg = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(&serde_json::to_value(&msg).unwrap(), wire, "{wire}");
    msg
}

#[test]
fn requests_are_tagged_by_t_beside_their_id() {
    let line = r#"{"t":"plan","id":7,"disk":"wwn-0x5002538e40a1b2c3","sequence":4,"kind":"whole","encrypt":true,"x":1}"#;
    let msg: ClientMsg = serde_json::from_str(line).unwrap();
    assert_eq!(msg.id, 7);
    assert!(
        msg.request
            == Request::Plan {
                disk: DiskId("wwn-0x5002538e40a1b2c3".to_owned()),
                sequence: 4,
                kind: PlanKind::Whole,
                encrypt: true
            }
    );
}

#[test]
fn every_request_survives_the_wire() {
    let requests = [
        json!({"t": "hello", "id": 1, "proto": 1, "role": "gui"}),
        json!({"t": "take_control", "id": 2}),
        json!({"t": "rescan", "id": 3}),
        json!({"t": "plan", "id": 4, "disk": "serial-A", "sequence": 9, "kind": "free_space",
               "region": {"start_bytes": 1_048_576, "size_bytes": 4096}, "encrypt": false}),
        json!({"t": "plan", "id": 5, "disk": "serial-A", "sequence": 9, "kind": "shrink",
               "partition": 3, "keeps_bytes": 300, "encrypt": true}),
        json!({"t": "check_shrink", "id": 6, "disk": "serial-A", "sequence": 9, "partition": 3}),
        json!({"t": "confirm", "id": 7, "plan_id": 2, "plan_digest": "ab", "typed": "ERASE",
               "bitlocker_key_ack": false}),
        json!({"t": "check_passphrase", "id": 8, "value": "correct horse"}),
        json!({"t": "check_passphrase", "id": 8, "same_as_login": true}),
        json!({"t": "suggest_names", "id": 8, "full_name": "Élise Example"}),
        json!({"t": "answer", "id": 9, "answer": {"kind": "keyboard", "layout": "de",
               "variant": "nodeadkeys", "keymap": "de-latin1-nodeadkeys"}}),
        json!({"t": "answer", "id": 10, "answer": {"kind": "language", "locale": "en_GB.UTF-8"}}),
        json!({"t": "answer", "id": 11, "answer": {"kind": "timezone", "zone": "Europe/Berlin"}}),
        json!({"t": "answer", "id": 12, "answer": {"kind": "hostname", "name": "alice-laptop"}}),
        json!({"t": "answer", "id": 13, "answer": {"kind": "user", "name": "alice",
               "full_name": "Alice", "password": "hunter2"}}),
        json!({"t": "answer", "id": 14, "answer": {"kind": "disk_passphrase", "value": "a",
               "repeat": "a", "accept_weak": true, "accept_untypable": false}}),
        json!({"t": "answer", "id": 14, "answer": {"kind": "disk_passphrase_same_as_login",
               "accept_weak": false}}),
        json!({"t": "answer", "id": 15, "answer": {"kind": "theme", "name": "mars"}}),
        json!({"t": "answer", "id": 16, "answer": {"kind": "wifi", "copy_profile": true}}),
        json!({"t": "answer", "id": 16, "answer": {"kind": "wifi", "copy_profile": false}}),
        json!({"t": "answer", "id": 17, "answer": {"kind": "secure_boot_after_first_start",
               "enroll": true}}),
        json!({"t": "recovery_key_saved", "id": 18}),
        json!({"t": "finish", "id": 19}),
        json!({"t": "retry", "id": 20}),
        json!({"t": "cancel", "id": 20}),
        json!({"t": "unfinished", "id": 21, "action": "install_again"}),
        json!({"t": "unfinished", "id": 21, "action": "forget"}),
        json!({"t": "repair", "id": 22, "action": {"kind": "start"}}),
        json!({"t": "repair", "id": 22, "action": {"kind": "unlock", "disk": "serial-A",
               "secret": "x"}}),
        json!({"t": "repair", "id": 22, "action": {"kind": "fix_startup"}}),
        json!({"t": "repair", "id": 23, "action": {"kind": "undo_to_snapshot", "snapshot": 4,
               "when": "next_start"}}),
        json!({"t": "repair", "id": 23, "action": {"kind": "undo_to_snapshot", "snapshot": 4,
               "when": "now"}}),
        json!({"t": "repair", "id": 23, "action": {"kind": "reinstall_keep_files"}}),
        json!({"t": "repair", "id": 23, "action": {"kind": "open_terminal"}}),
        json!({"t": "repair", "id": 23, "action": {"kind": "close_terminal"}}),
        json!({"t": "repair", "id": 23, "action": {"kind": "leave"}}),
        json!({"t": "save_log", "id": 24, "to": "/dev/sdb1"}),
        json!({"t": "try_mars", "id": 24}),
        json!({"t": "restart", "id": 25}),
        json!({"t": "power_off", "id": 26}),
    ];
    for wire in &requests {
        request_round_trip(wire);
        let line = serde_json::to_vec(wire).unwrap();
        let read = ClientMsg::from_line(&line).unwrap();
        assert_eq!(&serde_json::to_value(&read).unwrap(), wire, "{wire}");
    }
}

#[test]
fn a_confirm_without_the_tick_field_means_no_tick() {
    let wire = json!({"t": "confirm", "id": 1, "plan_id": 1, "plan_digest": "d", "typed": "x"});
    let msg: ClientMsg = serde_json::from_value(wire).unwrap();
    let Request::Confirm {
        bitlocker_key_ack, ..
    } = msg.request
    else {
        panic!("a confirm")
    };
    assert!(!bitlocker_key_ack);
}

#[test]
fn a_same_as_login_check_has_no_passphrase_field() {
    let wire = json!({"t": "check_passphrase", "id": 3, "same_as_login": true});
    let msg = request_round_trip(&wire);
    let Request::CheckPassphrase {
        value,
        same_as_login,
    } = msg.request
    else {
        panic!("a passphrase check")
    };
    assert!(value.is_none() && same_as_login);
}

#[test]
fn an_unknown_request_does_not_parse() {
    let wire = json!({"t": "format_everything", "id": 1});
    assert!(serde_json::from_value::<ClientMsg>(wire).is_err());
}

fn engine_round_trip(msg: &EngineMsg) -> Value {
    let wire = serde_json::to_value(msg).unwrap();
    let back: EngineMsg = serde_json::from_value(wire.clone()).unwrap();
    assert!(&back == msg, "{wire}");
    wire
}

#[test]
fn a_reply_says_nothing_more_when_the_request_was_taken() {
    let wire = engine_round_trip(&EngineMsg::Reply {
        id: 4,
        refused: None,
    });
    assert_eq!(wire, json!({"t": "reply", "id": 4}));
    let wire = engine_round_trip(&EngineMsg::Reply {
        id: 5,
        refused: Some(RequestRefusal::WrongState),
    });
    assert_eq!(
        wire,
        json!({"t": "reply", "id": 5, "refused": {"code": "wrong_state"}})
    );
}

#[test]
fn a_repair_names_the_system_it_set_aside_and_the_startup_files_it_wrote() {
    let effect = DiskEffect::ChangedSafely {
        changes: vec![
            DiskChange::SystemSetAside {
                kept_as: "@old-20261210-120000".to_owned(),
            },
            DiskChange::StartupFilesWritten,
        ],
    };
    let wire = serde_json::to_value(&effect).unwrap();
    assert_eq!(
        wire,
        json!({"t": "changed_safely", "changes": [
            {"t": "system_set_aside", "kept_as": "@old-20261210-120000"},
            {"t": "startup_files_written"}
        ]})
    );
    assert_eq!(serde_json::from_value::<DiskEffect>(wire).unwrap(), effect);
}

#[test]
fn a_shrunk_filesystem_is_a_change_of_its_own_before_the_table_shows_it() {
    let effect = DiskEffect::ChangedSafely {
        changes: vec![DiskChange::FilesystemShrunk {
            partuuid: "c0ffee00-0000-4000-8000-000000000003".to_owned(),
            from_bytes: 500_000_000_000,
            to_bytes: 300_000_000_000,
        }],
    };
    let wire = serde_json::to_value(&effect).unwrap();
    assert_eq!(
        wire,
        json!({"t": "changed_safely", "changes": [
            {"t": "filesystem_shrunk", "partuuid": "c0ffee00-0000-4000-8000-000000000003",
             "from_bytes": 500_000_000_000_u64, "to_bytes": 300_000_000_000_u64}
        ]})
    );
    assert_eq!(serde_json::from_value::<DiskEffect>(wire).unwrap(), effect);
}

#[test]
fn passphrase_strength_answers_the_request_it_scored() {
    let wire = engine_round_trip(&EngineMsg::PassphraseStrength {
        id: 12,
        strength: PassphraseStrength {
            score: 1,
            weak: true,
            feedback: vec![crate::strength::StrengthFeedback::SameAsLogin],
            untypable: vec![3],
        },
    });
    assert_eq!(
        wire,
        json!({"t": "passphrase_strength", "id": 12, "score": 1, "weak": true,
               "feedback": ["same_as_login"], "untypable": [3]})
    );
}

#[test]
fn suggested_names_answer_the_request_that_asked() {
    let wire = engine_round_trip(&EngineMsg::SuggestedNames {
        id: 8,
        username: "elise".to_owned(),
        hostname: "elise-mars".to_owned(),
    });
    assert_eq!(
        wire,
        json!({"t": "suggested_names", "id": 8, "username": "elise", "hostname": "elise-mars"})
    );
}

#[test]
fn the_catalog_and_log_targets_are_facts_with_their_lists_at_the_top() {
    let wire = engine_round_trip(&EngineMsg::Catalog {
        keyboards: vec![CatalogKeyboard {
            layout: "de".to_owned(),
            variant: "nodeadkeys".to_owned(),
            name: "German (no dead keys)".to_owned(),
            console_keymap: "de-latin1-nodeadkeys".to_owned(),
        }],
        zones: vec![CatalogZone {
            id: "Europe/Berlin".to_owned(),
            country_code: "DE".to_owned(),
        }],
        locales: vec!["de_DE.UTF-8".to_owned()],
        themes: vec![CatalogTheme {
            id: "mars".to_owned(),
            name: "Mars".to_owned(),
            dark: true,
            colors: BTreeMap::from([
                ("bg".to_owned(), "#121212".to_owned()),
                ("accent".to_owned(), "#FF8A4C".to_owned()),
            ]),
            wallpaper: Some(
                "/usr/share/mars/wallpapers/marsian83/mars-wallpapers/olympus-mons.jpg".to_owned(),
            ),
        }],
    });
    assert_eq!(
        wire["themes"][0],
        json!({"id": "mars", "name": "Mars", "dark": true,
               "colors": {"accent": "#FF8A4C", "bg": "#121212"},
               "wallpaper": "/usr/share/mars/wallpapers/marsian83/mars-wallpapers/olympus-mons.jpg"})
    );
    assert_eq!(wire["t"], "catalog");
    assert_eq!(
        wire["keyboards"][0]["console_keymap"],
        "de-latin1-nodeadkeys"
    );
    assert_eq!(wire["zones"][0]["country_code"], "DE");
    let wire = engine_round_trip(&EngineMsg::LogTargets {
        targets: vec![LogTarget {
            device: "/dev/sdb1".to_owned(),
            label: Some("STICK".to_owned()),
            size_bytes: 1 << 30,
            fs: LogFs::Exfat,
        }],
    });
    assert_eq!(
        wire["targets"][0],
        json!({"device": "/dev/sdb1", "label": "STICK", "size_bytes": 1_073_741_824_u64,
               "fs": "exfat"})
    );
}

#[test]
fn the_recovery_key_and_patches_survive_the_wire() {
    engine_round_trip(&EngineMsg::RecoveryKey {
        key: Secret::new("fejf-lbbl".to_owned()),
    });
    engine_round_trip(&EngineMsg::StatePatch {
        patch: json!({"phase": "asking", "plan_id": null}),
    });
}

#[test]
fn a_free_space_plan_names_its_region() {
    let wire = json!({"t": "plan", "id": 4, "disk": "serial-A", "sequence": 9, "kind": "free_space",
                      "region": {"start_bytes": 10, "size_bytes": 20}, "encrypt": false});
    let msg = request_round_trip(&wire);
    let Request::Plan { kind, .. } = msg.request else {
        panic!("a plan")
    };
    assert_eq!(
        kind,
        PlanKind::FreeSpace {
            region: Region {
                start_bytes: 10,
                size_bytes: 20
            }
        }
    );
}
