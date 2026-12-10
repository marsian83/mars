use serde_json::Value;
use serde_json::json;

use super::*;
use crate::effect::DiskChange;
use crate::effect::DiskEffect;
use crate::effect::UnfinishedAction;
use crate::failure::ErrorAction;
use crate::failure::ErrorCode;
use crate::failure::ErrorDetail;
use crate::install_state::Step;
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
               "region": {"start_bytes": 1048576, "size_bytes": 4096}, "encrypt": false}),
        json!({"t": "plan", "id": 5, "disk": "serial-A", "sequence": 9, "kind": "shrink",
               "partition": 3, "keeps_bytes": 300, "encrypt": true}),
        json!({"t": "check_shrink", "id": 6, "disk": "serial-A", "sequence": 9, "partition": 3}),
        json!({"t": "confirm", "id": 7, "plan_id": 2, "plan_digest": "ab", "typed": "ERASE",
               "bitlocker_key_ack": false}),
        json!({"t": "check_passphrase", "id": 8, "value": "correct horse"}),
        json!({"t": "answer", "id": 9, "answer": {"kind": "keyboard", "layout": "de",
               "variant": "nodeadkeys", "keymap": "de-latin1-nodeadkeys"}}),
        json!({"t": "answer", "id": 10, "answer": {"kind": "language", "locale": "en_GB.UTF-8"}}),
        json!({"t": "answer", "id": 11, "answer": {"kind": "timezone", "zone": "Europe/Berlin"}}),
        json!({"t": "answer", "id": 12, "answer": {"kind": "hostname", "name": "alice-laptop"}}),
        json!({"t": "answer", "id": 13, "answer": {"kind": "user", "name": "alice",
               "full_name": "Alice", "password": "hunter2"}}),
        json!({"t": "answer", "id": 14, "answer": {"kind": "disk_passphrase", "value": "a",
               "repeat": "a", "accept_weak": true, "accept_untypable": false}}),
        json!({"t": "answer", "id": 15, "answer": {"kind": "theme", "name": "mars"}}),
        json!({"t": "answer", "id": 16, "answer": {"kind": "wifi", "copy_profile": true}}),
        json!({"t": "answer", "id": 17, "answer": {"kind": "secure_boot_after_first_start",
               "enroll": true}}),
        json!({"t": "recovery_key_saved", "id": 18}),
        json!({"t": "finish", "id": 19}),
        json!({"t": "retry", "id": 20}),
        json!({"t": "cancel", "id": 20}),
        json!({"t": "unfinished", "id": 21, "action": "install_again"}),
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
        json!({"t": "repair", "id": 23, "action": {"kind": "leave"}}),
        json!({"t": "save_log", "id": 24, "to": "/dev/sdb1"}),
        json!({"t": "restart", "id": 25}),
        json!({"t": "power_off", "id": 26}),
    ];
    for wire in &requests {
        request_round_trip(wire);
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
fn an_error_carries_its_code_step_effect_detail_and_actions_at_the_top() {
    let wire = engine_round_trip(&EngineMsg::Error {
        failure: Failure {
            code: ErrorCode::ToolFailed,
            step: Some(Step::WriteImage),
            disk_effect: DiskEffect::Unfinished {
                next_boot_offers: vec![UnfinishedAction::InstallAgain],
            },
            detail: Some(ErrorDetail {
                tool: "mars-write".to_owned(),
                exit_code: Some(5),
                stderr_tail: vec!["read error at 12884901888".to_owned()],
            }),
            actions: vec![ErrorAction::Retry, ErrorAction::Cancel],
        },
    });
    assert_eq!(wire["t"], "error");
    assert_eq!(wire["code"], "tool_failed");
    assert_eq!(wire["step"], "write_image");
    assert_eq!(wire["disk_effect"]["t"], "unfinished");
    assert_eq!(wire["actions"], json!(["retry", "cancel"]));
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
fn the_recovery_key_and_shrink_checks_survive_the_wire() {
    engine_round_trip(&EngineMsg::RecoveryKey {
        key: Secret::new("fejf-lbbl".to_owned()),
    });
    engine_round_trip(&EngineMsg::ShrinkCheck {
        disk: DiskId("serial-A".to_owned()),
        partition: 3,
        status: ShrinkCheckStatus::Clean {
            min_keep_bytes: 1,
            max_keep_bytes: 2,
        },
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
