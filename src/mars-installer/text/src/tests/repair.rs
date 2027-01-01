use serde_json::Value;
use serde_json::json;

use super::Rig;
use super::state;
use crate::input::Key;
use crate::look::Look;

const DISK: &str = "nvme-Example_NVMe_1TB_S5GXNG0N654321B";
const USB_DISK: &str = "usb-Example_Stick";
const UPDATE_WHEN: u64 = 1_796_306_700;
const INSTALL_WHEN: u64 = 1_763_661_720;

fn row_with<'screen>(screen: &'screen [String], text: &str) -> (usize, &'screen str) {
    screen
        .iter()
        .enumerate()
        .find(|(_, row)| row.contains(text))
        .map_or_else(
            || panic!("no row shows {text:?}:\n{}", screen.join("\n")),
            |(at, row)| (at, row.as_str()),
        )
}

fn found() -> Value {
    json!([
        {"disk": DISK, "model": "Example NVMe 1TB", "root_path": "/dev/nvme0n1p2", "encrypted": true},
        {"disk": USB_DISK, "model": "Example Stick", "root_path": "/dev/sda2", "encrypted": false}
    ])
}

fn unlocked(hibernated: bool) -> Value {
    json!({"disk": DISK, "hibernated": hibernated, "undo_points": [
        {"number": 12, "when": UPDATE_WHEN, "kind": "update", "kernel": "6.18.1-arch1-1"},
        {"number": 9, "when": INSTALL_WHEN, "kind": "install", "kernel": null}
    ]})
}

fn repair_patch(repair: &Value) -> Value {
    json!({"t": "state_patch", "patch": {"phase": "repairing", "repair": repair}})
}

fn looking() -> Rig {
    let mut rig = Rig::windows_laptop();
    rig.press(&Key::Char('r'));
    let start = rig.last_sent();
    assert_eq!(start["t"], "repair");
    assert_eq!(start["action"], json!({"kind": "start"}));
    rig.hear(repair_patch(
        &json!({"looking": true, "found": [], "unlocked": null,
                                  "task": null, "terminal": null}),
    ));
    rig
}

fn found_list() -> Rig {
    let mut rig = looking();
    let start_id = 2;
    rig.hear(repair_patch(&json!({"looking": false, "found": found()})));
    rig.hear(json!({"t": "reply", "id": start_id}));
    rig
}

fn at_actions(hibernated: bool) -> Rig {
    let mut rig = found_list();
    rig.press(&Key::Enter);
    rig.type_text("correct horse");
    rig.press(&Key::Enter);
    let unlock = rig.last_sent();
    rig.hear(repair_patch(&json!({"unlocked": unlocked(hibernated)})));
    rig.hear(json!({"t": "reply", "id": unlock["id"]}));
    rig
}

fn task(job: &str, status: &Value) -> Value {
    repair_patch(&json!({"task": {"job": job, "status": status}}))
}

#[test]
fn the_first_screen_offers_repair_and_r_starts_looking() {
    let rig = Rig::windows_laptop();
    assert!(rig.screen(Look::FULL)[23].contains("R Repair Mars"));
    let mut rig = looking();
    let screen = rig.screen(Look::FULL);
    assert_eq!(row_with(&screen, "Repair Mars").0, 2);
    row_with(&screen, "Looking for Mars on this computer's disks…");
    assert!(!screen[23].contains("Esc Back"));
    rig.press(&Key::Enter);
    assert!(rig.take_sent().is_empty());
}

#[test]
fn the_found_installs_name_their_disk_and_whether_they_are_locked() {
    let rig = found_list();
    let screen = rig.screen(Look::FULL);
    assert!(
        row_with(&screen, "(*) Mars on the Example NVMe 1TB  /dev/nvme0n1p2")
            .1
            .starts_with('>')
    );
    row_with(&screen, "Encrypted. You unlock it next.");
    row_with(&screen, "( ) Mars on the Example Stick  /dev/sda2");
    row_with(&screen, "Not encrypted.");
    assert!(screen[23].contains("Esc Back"));
    assert!(screen[23].trim_end().ends_with("Enter Open"));
}

#[test]
fn nothing_found_says_so_and_back_leaves() {
    let mut rig = looking();
    rig.hear(repair_patch(&json!({"looking": false})));
    rig.hear(json!({"t": "reply", "id": 2}));
    assert!(
        rig.text()
            .contains("No Mars was found on this computer's disks.")
    );
    rig.press(&Key::Escape);
    rig.accept_last_leave();
    assert_eq!(row_with(&rig.screen(Look::FULL), "Welcome to Mars").0, 2);
}

#[test]
fn a_wrong_secret_says_so_and_lets_you_try_again() {
    let mut rig = found_list();
    rig.press(&Key::Enter);
    let screen = rig.screen(Look::FULL);
    assert_eq!(
        row_with(&screen, "Unlock Mars on the Example NVMe 1TB").0,
        2
    );
    row_with(&screen, "Passphrase or recovery key");
    rig.press(&Key::Enter);
    assert!(rig.take_sent().is_empty());
    assert!(
        rig.text()
            .contains("Type the passphrase or the recovery key first.")
    );
    rig.type_text("wrong");
    assert!(rig.text().contains("> •••••"));
    rig.press(&Key::Enter);
    let unlock = rig.last_sent();
    assert_eq!(
        unlock["action"],
        json!({"kind": "unlock", "disk": DISK, "secret": "wrong"})
    );
    rig.hear(json!({"t": "reply", "id": unlock["id"], "refused": {"code": "wrong_secret"}}));
    let screen = rig.screen(Look::FULL);
    row_with(
        &screen,
        "That passphrase or recovery key doesn't open this disk.",
    );
    assert!(!rig.text().contains("•••••"));
    rig.type_text("right");
    rig.press(&Key::Enter);
    let unlock = rig.last_sent();
    assert_eq!(unlock["action"]["secret"], "right");
    rig.hear(repair_patch(&json!({"unlocked": unlocked(false)})));
    rig.hear(json!({"t": "reply", "id": unlock["id"]}));
    assert_eq!(
        row_with(&rig.screen(Look::FULL), "What should be repaired?").0,
        2
    );
}

#[test]
fn an_unencrypted_mars_opens_without_a_secret() {
    let mut rig = found_list();
    rig.press(&Key::Down);
    rig.press(&Key::Enter);
    let unlock = rig.last_sent();
    assert_eq!(
        unlock["action"],
        json!({"kind": "unlock", "disk": USB_DISK})
    );
}

#[test]
fn an_unencrypted_mars_that_does_not_open_says_why_on_the_list() {
    let mut rig = found_list();
    rig.press(&Key::Down);
    rig.press(&Key::Enter);
    let unlock = rig.last_sent();
    rig.hear(json!({"t": "reply", "id": unlock["id"], "refused": {"code": "disk_gone"}}));
    let text = rig.text();
    assert!(text.contains("Mars on the Example Stick"), "{text}");
    assert!(text.contains("That disk is gone."), "{text}");
}

#[test]
fn the_actions_list_every_repair_and_leave() {
    let mut rig = at_actions(false);
    let screen = rig.screen(Look::FULL);
    row_with(
        &screen,
        "Mars on the Example NVMe 1TB is open. Pick what to do.",
    );
    assert!(row_with(&screen, "(*) Fix start-up").1.starts_with('>'));
    row_with(&screen, "( ) Undo to an earlier point");
    row_with(&screen, "( ) Reinstall Mars, keep my files");
    row_with(&screen, "( ) Open a terminal in Mars");
    row_with(&screen, "( ) Save the log");
    assert!(screen[23].contains("L Leave"));
    assert!(!screen[23].contains("Esc Back"));
    assert!(screen[23].trim_end().ends_with("Enter Fix start-up"));
    rig.press(&Key::Char('l'));
    assert_eq!(rig.last_sent()["action"], json!({"kind": "leave"}));
}

#[test]
fn a_hibernated_mars_offers_only_the_log_and_says_why() {
    let rig = at_actions(true);
    let text = rig.text();
    assert!(text.contains("Mars is hibernated on this disk. Start Mars and shut it down first."));
    assert!(text.contains("(*) Save the log"));
    assert!(!text.contains("Fix start-up"));
    assert!(!text.contains("Open a terminal"));
}

#[test]
fn fixing_start_up_shows_its_progress_then_offers_restart() {
    let mut rig = at_actions(false);
    rig.press(&Key::Enter);
    let order = rig.last_sent();
    assert_eq!(order["action"], json!({"kind": "fix_startup"}));
    rig.hear(task(
        "fix_startup",
        &json!({"state": "running", "progress": null}),
    ));
    rig.hear(json!({"t": "reply", "id": order["id"]}));
    let screen = rig.screen(Look::FULL);
    assert_eq!(row_with(&screen, "Fixing start-up…").0, 2);
    row_with(&screen, "Keep the computer on until this is done.");
    assert!(!screen[23].contains("Esc Back"));
    rig.hear(task(
        "fix_startup",
        &json!({"state": "running", "progress": {"done": 2, "total": 5}}),
    ));
    assert!(rig.text().contains("40 %"));
    rig.hear(task("fix_startup", &json!({"state": "done"})));
    let screen = rig.screen(Look::FULL);
    assert_eq!(row_with(&screen, "Start-up is fixed").0, 2);
    assert!(screen[23].contains("Esc Back"));
    assert!(screen[23].trim_end().ends_with("Enter Restart"));
    rig.press(&Key::Enter);
    assert_eq!(rig.last_sent()["t"], "restart");
    assert!(rig.text().contains("Restarting…"));
}

#[test]
fn a_failed_repair_names_the_failure_and_offers_the_log() {
    let mut rig = at_actions(false);
    rig.press(&Key::Enter);
    rig.accept();
    rig.hear(task(
        "fix_startup",
        &json!({"state": "failed", "failure": {"code": "firmware_refused", "step": null,
                "disk_effect": {"t": "untouched"}, "detail": null, "actions": ["save_log"]}}),
    ));
    let screen = rig.screen(Look::FULL);
    assert_eq!(row_with(&screen, "Couldn't fix start-up").0, 2);
    assert!(rig.text().contains(
        "The computer's firmware refused the new start-up entry. Nothing on the disk was changed."
    ));
    assert!(screen[23].contains("S Save the log"));
    rig.press(&Key::Char('s'));
    assert!(
        rig.text()
            .contains("Plug in a USB stick with room on it, then try again.")
    );
    rig.take_sent();
    rig.press(&Key::Escape);
    assert_eq!(
        row_with(&rig.screen(Look::FULL), "What should be repaired?").0,
        2
    );
}

#[test]
fn undo_lists_the_points_with_their_dates_and_leaves_the_restart_to_the_engine() {
    let mut rig = at_actions(false);
    rig.press(&Key::Down);
    rig.press(&Key::Enter);
    assert!(rig.take_sent().is_empty());
    let screen = rig.screen(Look::FULL);
    assert_eq!(row_with(&screen, "Undo to an earlier point").0, 2);
    assert!(
        row_with(&screen, "(*) Before the update of 3 December, 14:05")
            .1
            .starts_with('>')
    );
    row_with(&screen, "Kernel 6.18.1-arch1-1");
    row_with(
        &screen,
        "( ) Before apps were added, 20 November 2025, 18:02",
    );
    row_with(&screen, "[x] Restart when it's set up");
    assert!(screen[23].trim_end().ends_with("Enter Undo and restart"));
    rig.press(&Key::Down);
    rig.press(&Key::Enter);
    let order = rig.last_sent();
    assert_eq!(
        order["action"],
        json!({"kind": "undo_to_snapshot", "snapshot": 9, "when": "now"})
    );
    rig.hear(task(
        "undo_to_snapshot",
        &json!({"state": "running", "progress": null}),
    ));
    rig.hear(json!({"t": "reply", "id": order["id"]}));
    assert!(rig.text().contains("Setting up the undo…"));
    rig.hear(task("undo_to_snapshot", &json!({"state": "done"})));
    assert!(rig.take_sent().is_empty());
    let shown = rig.text();
    assert!(shown.contains("The undo is set up"));
    assert!(shown.contains("Restarting…"));
    assert!(!shown.contains("Enter Restart"));
    assert!(!shown.contains("Esc Back"));
    rig.press(&Key::Enter);
    rig.press(&Key::Escape);
    assert!(rig.take_sent().is_empty());
}

#[test]
fn an_undo_can_wait_for_the_next_start() {
    let mut rig = at_actions(false);
    rig.press(&Key::Down);
    rig.press(&Key::Enter);
    rig.press(&Key::Char(' '));
    let screen = rig.screen(Look::FULL);
    row_with(&screen, "[ ] Restart when it's set up");
    assert!(screen[23].trim_end().ends_with("Enter Undo"));
    rig.press(&Key::Enter);
    let order = rig.last_sent();
    assert_eq!(order["action"]["when"], "next_start");
    rig.hear(task("undo_to_snapshot", &json!({"state": "done"})));
    rig.hear(json!({"t": "reply", "id": order["id"]}));
    assert!(rig.take_sent().is_empty());
    assert!(
        rig.text()
            .contains("It happens the next time this computer starts.")
    );
    assert!(rig.text().contains("Enter Restart"));
    rig.hear(json!({"t": "state_patch", "patch": {"busy": "power"}}));
    assert!(rig.text().contains("Restarting…"));
    assert!(!rig.text().contains("Enter Restart"));
    assert!(!rig.text().contains("Esc Back"));
}

#[test]
fn reinstall_asks_first_and_says_what_stays() {
    let mut rig = at_actions(false);
    rig.press(&Key::Down);
    rig.press(&Key::Down);
    rig.press(&Key::Enter);
    assert!(rig.take_sent().is_empty());
    let screen = rig.screen(Look::FULL);
    assert_eq!(
        row_with(&screen, "Reinstall Mars and keep your files?").0,
        2
    );
    row_with(
        &screen,
        "Stays          Your files, and your accounts with their passwords",
    );
    row_with(
        &screen,
        "Replaced       The system, and apps you added to it",
    );
    row_with(&screen, "Kept aside     The old system, as it was");
    assert!(screen[23].contains("Esc Back"));
    assert!(screen[23].trim_end().ends_with("Enter Reinstall"));
    rig.press(&Key::Enter);
    assert_eq!(
        rig.last_sent()["action"],
        json!({"kind": "reinstall_keep_files"})
    );
}

#[test]
fn back_from_the_reinstall_question_changes_nothing() {
    let mut rig = at_actions(false);
    rig.press(&Key::Down);
    rig.press(&Key::Down);
    rig.press(&Key::Enter);
    rig.press(&Key::Escape);
    assert!(rig.take_sent().is_empty());
    assert!(rig.text().contains("(*) Reinstall Mars, keep my files"));
}

#[test]
fn a_mars_refused_as_hibernated_shows_the_reason() {
    let mut rig = at_actions(false);
    rig.press(&Key::Enter);
    let order = rig.last_sent();
    rig.hear(json!({"t": "reply", "id": order["id"], "refused": {"code": "mars_hibernated"}}));
    assert!(
        rig.text()
            .contains("Mars is hibernated on this disk. Start Mars and shut it down first.")
    );
}

#[test]
fn an_open_terminal_says_which_screen_it_is_on_and_enter_closes_it() {
    let mut rig = at_actions(false);
    for _ in 0..3 {
        rig.press(&Key::Down);
    }
    assert!(
        rig.screen(Look::FULL)[23]
            .trim_end()
            .ends_with("Enter Open terminal")
    );
    rig.press(&Key::Enter);
    let open = rig.last_sent();
    assert_eq!(open["action"], json!({"kind": "open_terminal"}));
    rig.hear(json!({"t": "reply", "id": open["id"]}));
    rig.hear(repair_patch(&json!({"terminal": {"open": true, "vt": 3}})));
    row_with(
        &rig.screen(Look::FULL),
        "A terminal is open on screen 3. Type exit there to come back.",
    );
    assert!(
        rig.screen(Look::FULL)[23]
            .trim_end()
            .ends_with("Enter Close the terminal")
    );
    rig.press(&Key::Escape);
    rig.press(&Key::Char('l'));
    assert!(rig.take_sent().is_empty());
    rig.press(&Key::Enter);
    let close = rig.last_sent();
    assert_eq!(close["action"], json!({"kind": "close_terminal"}));
    rig.hear(json!({"t": "reply", "id": close["id"]}));
    rig.hear(repair_patch(&json!({"terminal": {"open": false, "vt": 3}})));
    assert_eq!(
        row_with(&rig.screen(Look::FULL), "What should be repaired?").0,
        2
    );
}

#[test]
fn a_terminal_that_left_mars_mounted_shows_its_failure() {
    let mut rig = at_actions(false);
    rig.hear(repair_patch(
        &json!({"terminal": {"open": false, "vt": 3, "failed": {
        "code": "firmware_refused", "step": null, "disk_effect": {"t": "untouched"},
        "detail": null, "actions": ["save_log"]}}}),
    ));
    let text = rig.text();
    assert!(text.contains("What should be repaired?"));
    assert!(text.contains("The computer's firmware refused the new start-up entry."));
}

#[test]
fn leaving_goes_back_to_the_first_screen() {
    let mut rig = at_actions(false);
    rig.press(&Key::Char('l'));
    rig.accept_last_leave();
    assert_eq!(row_with(&rig.screen(Look::FULL), "Welcome to Mars").0, 2);
}

#[test]
fn an_unfinished_install_offers_repair_too() {
    let mut rig = Rig::connected();
    rig.hear(json!({"t": "control", "yours": true}));
    rig.hear(
        json!({"t": "unfinished", "found": {"disk": DISK, "model": "Example NVMe 1TB",
                    "stage": "complete", "offers": ["finish", "leave"]}}),
    );
    rig.hear(state("unfinished"));
    assert!(rig.screen(Look::FULL)[23].contains("R Repair Mars"));
    rig.press(&Key::Char('R'));
    assert_eq!(rig.last_sent()["action"], json!({"kind": "start"}));
}

#[test]
fn an_unreadable_record_can_be_forgotten() {
    let mut rig = Rig::connected();
    rig.hear(json!({"t": "control", "yours": true}));
    rig.hear(
        json!({"t": "unfinished", "found": {"disk": DISK, "model": "",
                    "stage": "unreadable_record", "offers": ["forget"]}}),
    );
    rig.hear(state("unfinished"));
    let screen = rig.screen(Look::FULL);
    assert_eq!(
        row_with(&screen, "Mars was being installed on this computer").0,
        2
    );
    row_with(&screen, "(*) Forget the record");
    rig.press(&Key::Enter);
    assert_eq!(
        rig.last_sent(),
        json!({"id": 2, "t": "unfinished", "action": "forget"})
    );
}

#[test]
fn leaving_a_shrink_alone_says_it_is_not_asked_again() {
    let mut rig = Rig::connected();
    rig.hear(json!({"t": "control", "yours": true}));
    rig.hear(
        json!({"t": "unfinished", "found": {"disk": DISK, "model": "Example NVMe 1TB",
                    "stage": "shrunk_only", "offers": ["install_again", "leave"]}}),
    );
    rig.hear(state("unfinished"));
    let screen = rig.screen(Look::FULL);
    row_with(&screen, "( ) Leave it as it is");
    row_with(&screen, "you're not asked about it again.");
}

#[test]
fn a_front_end_joining_mid_repair_opens_where_the_repair_is() {
    let mut rig = Rig::connected();
    rig.hear(json!({"t": "control", "yours": true}));
    let mut repairing = state("repairing");
    repairing["state"]["repair"] = json!({"looking": false, "found": found(),
                                          "unlocked": unlocked(false), "task": null,
                                          "terminal": null});
    rig.hear(repairing);
    assert_eq!(
        row_with(&rig.screen(Look::FULL), "What should be repaired?").0,
        2
    );
}

#[test]
fn repair_screens_stay_ascii_on_a_serial_console() {
    let mut rig = at_actions(false);
    assert!(rig.screen(Look::PLAIN).iter().all(|row| row.is_ascii()));
    rig.press(&Key::Down);
    rig.press(&Key::Enter);
    assert!(rig.screen(Look::PLAIN).iter().all(|row| row.is_ascii()));
}

impl Rig {
    fn accept_last_leave(&mut self) {
        let leave = self.last_sent();
        assert_eq!(leave["action"], json!({"kind": "leave"}));
        self.hear(json!({"t": "state_patch", "patch": {"phase": "scanning", "repair": null}}));
        self.hear(json!({"t": "reply", "id": leave["id"]}));
    }
}
