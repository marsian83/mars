use super::*;

const LIBREOFFICE_INSTALL: &[&str] = &[
    r#"{"started": true}"#,
    r#"{"stage": "download"}"#,
    r#"{"bytes_done": 52000000}"#,
    r#"{"stage": "install"}"#,
    r#"{"changing": true}"#,
    r#"{"step": {"n": 2, "of": 4, "package": "libreoffice-fresh"}}"#,
    r#"{"log": "(1/2) Arming ConditionNeedsUpdate..."}"#,
    r#"{"log": "(2/2) Updating the desktop file MIME type cache..."}"#,
    r#"{"log": "error: command failed to execute correctly"}"#,
    r#"{"log": "warning: /etc/libreoffice/sofficerc installed as /etc/libreoffice/sofficerc.pacnew"}"#,
    r#"{"done": {"unchanged": false, "freed": 0}}"#,
];

fn install_plan() -> Value {
    json!({
        "id": "plan-3",
        "kind": "install",
        "title": "LibreOffice",
        "apps": ["org.libreoffice.LibreOffice"],
        "download": 104_000_000,
        "restart": true,
    })
}

fn progress_after(lines: &[&str]) -> Progress {
    let mut progress = Progress::for_plan("job-1".to_string(), &install_plan());
    for line in lines {
        progress.heard(HelperLine::parsed(line).unwrap());
    }
    progress
}

#[test]
fn helper_lines_parse_into_what_they_say() {
    assert_eq!(
        HelperLine::parsed(r#"{"step": {"n": 1, "of": 3, "package": "gimp"}}"#),
        Some(HelperLine::Step(Step {
            n: 1,
            of: 3,
            package: "gimp".to_string(),
        }))
    );
    assert_eq!(
        HelperLine::parsed(
            r#"{"failed": {"code": "no_space", "msg": "Full.", "unchanged": true}}"#
        ),
        Some(HelperLine::Failed(Failure {
            code: "no_space".to_string(),
            msg: "Full.".to_string(),
            unchanged: true,
        }))
    );
    assert_eq!(HelperLine::parsed(r#"{"stage": "teleport"}"#), None);
    assert_eq!(HelperLine::parsed("not json"), None);
}

#[test]
fn a_download_reports_its_share_of_the_planned_bytes() {
    let shown = progress_after(&LIBREOFFICE_INSTALL[..3]).to_json();
    assert_eq!(shown["stage"], "download");
    assert_eq!(shown["bytes_done"], 52_000_000);
    assert_eq!(shown["bytes_total"], 104_000_000);
    assert_eq!(shown["fraction"], 0.5);
    assert_eq!(shown["cancellable"], true);
}

#[test]
fn changing_the_system_ends_cancelling_and_steps_give_the_fraction() {
    let shown = progress_after(&LIBREOFFICE_INSTALL[..6]).to_json();
    assert_eq!(shown["stage"], "install");
    assert_eq!(shown["cancellable"], false);
    assert_eq!(shown["step"]["package"], "libreoffice-fresh");
    assert_eq!(shown["fraction"], 0.25);
}

#[test]
fn a_finished_job_names_failed_hooks_pacnew_files_and_the_restart() {
    let progress = progress_after(LIBREOFFICE_INSTALL);
    let shown = progress.to_json();
    assert_eq!(shown["stage"], "done");
    assert_eq!(shown["error"], Value::Null);
    assert_eq!(shown["apps"], json!(["org.libreoffice.LibreOffice"]));
    let outcome = &shown["outcome"];
    assert_eq!(outcome["unchanged"], false);
    assert_eq!(outcome["restart"], true);
    assert_eq!(
        outcome["hook_errors"],
        json!(["Updating the desktop file MIME type cache"])
    );
    assert_eq!(outcome["pacnew"], 1);
    assert_eq!(outcome["lines"].as_array().unwrap().len(), 1);
    assert!(shown["ended"].is_i64());
    assert!(progress.changed_system());
}

#[test]
fn a_helper_cancel_ends_as_canceled_with_nothing_changed() {
    let progress = progress_after(&[
        r#"{"started": true}"#,
        r#"{"stage": "download"}"#,
        r#"{"failed": {"code": "canceled", "msg": "Canceled. Your system is unchanged.", "unchanged": true}}"#,
    ]);
    let shown = progress.to_json();
    assert_eq!(shown["stage"], "canceled");
    assert_eq!(shown["error"]["code"], "canceled");
    assert_eq!(shown["outcome"]["unchanged"], true);
    assert_eq!(shown["outcome"]["restart"], false);
    assert!(!progress.changed_system());
}

#[test]
fn pkexec_refusing_before_the_helper_starts_is_a_cancel_named_auth_refused() {
    let mut progress = progress_after(&[]);
    progress.helper_exited(Some(126));
    let shown = progress.to_json();
    assert_eq!(shown["stage"], "canceled");
    assert_eq!(shown["error"]["code"], "auth_refused");
}

#[test]
fn a_helper_that_stops_without_a_last_line_after_changing_asks_for_repair() {
    let mut progress = progress_after(&LIBREOFFICE_INSTALL[..5]);
    progress.helper_exited(Some(1));
    let shown = progress.to_json();
    assert_eq!(shown["error"]["code"], "pacman_failed");
    assert_eq!(
        shown["error"]["msg"],
        "Something went wrong. Repair finishes the job."
    );
    assert_eq!(shown["outcome"]["unchanged"], false);
}

#[test]
fn the_helpers_own_failure_is_kept_when_it_exits() {
    let mut progress = progress_after(&[
        r#"{"started": true}"#,
        r#"{"failed": {"code": "busy", "msg": "Busy. Your system is unchanged.", "unchanged": true}}"#,
    ]);
    progress.helper_exited(Some(1));
    assert_eq!(progress.to_json()["error"]["code"], "busy");
}
