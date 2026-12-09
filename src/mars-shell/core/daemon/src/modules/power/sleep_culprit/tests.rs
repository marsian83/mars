
use std::fmt::Write as _;

use super::*;

const CLEAN_SLEEP: &str = "\
mars-sleep: suspend
[2351155.900000] mars-sleep: pre
[2351155.938649] PM: suspend entry (s2idle)
[2351155.969572] Freezing user space processes
[2351155.972571] Freezing user space processes completed (elapsed 0.002 seconds)
[2351156.100000] ACPI: PM: Saving platform NVS memory
[2351156.136072] pci 0000:00:00.0: PM: pci_pm_suspend_noirq returned 0 after 25 usecs
[2351156.136119] ath10k_pci 0000:01:00.0: PM: calling pci_pm_suspend_noirq @ 732209, parent: 0000:00:02.2
[2351157.400000] amdgpu 0000:04:00.0: PM: pci_pm_resume returned 0 after 344537 usecs
[2351157.500000] sound pcmC2D0c: PM: do_pcm_resume [snd_pcm] returned 0 after 12 usecs
[2351157.927400] PM: suspend exit
";

fn told(kernel_log: &str) -> Option<(&'static str, String)> {
    SleepCulprit::named_in(kernel_log).map(|culprit| (culprit.title(), culprit.told()))
}

fn after_a_suspend(kernel_lines: &str) -> Option<(&'static str, String)> {
    told(&format!("mars-sleep: suspend\n{kernel_lines}"))
}

fn a_failed_freeze_of(tasks: &[&str]) -> String {
    let mut log = String::from(
        "[40.0] Freezing user space processes failed after 20.008 seconds (9 tasks refusing to freeze, wq_busy=0):\n",
    );
    for (thread, task) in tasks.iter().enumerate() {
        writeln!(
            log,
            "[40.0] task:{task:<15} state:D stack:0     pid:{thread} tgid:{thread} ppid:1"
        )
        .unwrap();
    }
    log
}

#[test]
fn a_sleep_where_every_device_was_quick_names_nobody() {
    assert_eq!(told(CLEAN_SLEEP), None);
    assert_eq!(told(""), None);
}

#[test]
fn the_slowest_device_to_wake_is_named_with_its_time() {
    let log = format!(
        "{CLEAN_SLEEP}\
[2351158.1] nvme 0000:03:00.0: PM: pci_pm_resume returned 0 after 2400000 usecs
[2351158.2] iwlwifi 0000:00:14.3: PM: pci_pm_resume returned 0 after 52100000 usecs
"
    );
    assert_eq!(
        told(&log),
        Some((
            "Slow to wake",
            "iwlwifi (0000:00:14.3) took 52 s to wake".into()
        ))
    );
}

#[test]
fn a_devices_wake_is_all_its_resume_phases_together() {
    let log = "\
[1.0] nvme 0000:03:00.0: PM: pci_pm_resume_noirq returned 0 after 1500000 usecs
[1.1] iwlwifi 0000:00:14.3: PM: pci_pm_resume returned 0 after 1900000 usecs
[1.2] nvme 0000:03:00.0: PM: pci_pm_resume returned -5 after 1500000 usecs
";
    assert_eq!(
        after_a_suspend(log),
        Some((
            "Slow to wake",
            "nvme (0000:03:00.0) took 3.0 s to wake".into()
        ))
    );
}

#[test]
fn a_device_slow_to_go_to_sleep_is_not_slow_to_wake() {
    let log = "[1.0] nvme 0000:03:00.0: PM: pci_pm_suspend returned 0 after 9000000 usecs\n";
    assert_eq!(after_a_suspend(log), None);
}

#[test]
fn only_a_log_the_hook_marked_as_a_suspend_names_a_slow_device() {
    let slow = "[9.0] nvme 0000:03:00.0: PM: pci_pm_resume returned 0 after 9000000 usecs\n";
    assert_eq!(told(slow), None);
    assert_eq!(told(&format!("mars-sleep: hibernate\n{slow}")), None);
    assert!(after_a_suspend(slow).is_some());
}

#[test]
fn a_hibernation_is_known_by_the_hooks_first_line() {
    assert!(followed_hibernation(
        "mars-sleep: hibernate\n[1.0] PM: hibernation: hibernation entry\n"
    ));
    assert!(!followed_hibernation(CLEAN_SLEEP));
    assert!(!followed_hibernation(""));
}

#[test]
fn the_device_that_stopped_the_sleep_is_named() {
    let log = "\
[10.5] xhci_hcd 0000:00:14.0: PM: pci_pm_suspend returned -16 after 149 usecs
[10.5] xhci_hcd 0000:00:14.0: PM: failed to suspend async: error -16
[10.6] PM: Some devices failed to suspend, or early wake event detected
[10.7] ehci 0000:00:1a.0: PM: failed to recover async: error -5
[10.9] nvme 0000:03:00.0: PM: pci_pm_resume returned 0 after 3000000 usecs
";
    assert_eq!(
        after_a_suspend(log),
        Some((
            "Couldn't sleep",
            "xhci_hcd (0000:00:14.0) stopped the sleep".into()
        ))
    );
}

#[test]
fn a_device_that_stops_a_hibernation_powering_off_is_named() {
    let log = "mars-sleep: hibernate\n[1.0] nvidia 0000:01:00.0: PM: failed to hibernate async: error -5\n";
    assert_eq!(
        told(log),
        Some((
            "Couldn't sleep",
            "nvidia (0000:01:00.0) stopped the sleep".into()
        ))
    );
}

#[test]
fn tasks_that_would_not_freeze_are_named_once_each_until_tasks_restart() {
    let log = format!(
        "{}\
[40.0] Call Trace:
[40.1] OOM killer enabled.
[40.1] Restarting tasks ... done.
[70.0] task:kworker/1:2     state:D stack:0     pid:369   tgid:369   ppid:2      flags:0x00080000
",
        a_failed_freeze_of(&["rclone", "rclone", "Web Content"])
    );
    assert_eq!(
        after_a_suspend(&log),
        Some((
            "Couldn't sleep",
            "rclone and Web Content wouldn't pause for sleep".into()
        ))
    );
}

#[test]
fn refusing_tasks_are_listed_in_words() {
    let listed = |tasks: &[&str]| after_a_suspend(&a_failed_freeze_of(tasks)).unwrap().1;
    assert_eq!(listed(&["a"]), "a wouldn't pause for sleep");
    assert_eq!(
        listed(&["a", "b", "c"]),
        "a, b and c wouldn't pause for sleep"
    );
    assert_eq!(
        listed(&["a", "b", "c", "d"]),
        "a, b and 2 more wouldn't pause for sleep"
    );
}

#[test]
fn kernel_tasks_that_would_not_freeze_are_named_too() {
    let log = "\
[40.0] Freezing remaining freezable tasks failed after 20.004 seconds (1 tasks refusing to freeze, wq_busy=0):
[40.0] task:nfsd            state:D stack:0     pid:812   tgid:812   ppid:2      flags:0x00208040
";
    assert_eq!(
        after_a_suspend(log),
        Some(("Couldn't sleep", "nfsd wouldn't pause for sleep".into()))
    );
}

#[test]
fn a_refusing_thread_is_named_after_its_process_when_that_is_known() {
    let log = "\
[40.0] Freezing user space processes failed after 20.008 seconds (3 tasks refusing to freeze, wq_busy=0):
[40.0] task:tokio-runtime-w state:D stack:0     pid:4322  tgid:4321  ppid:1      flags:0x00004006
[40.0] task:IPC I/O Child   state:D stack:0     pid:4323  tgid:4321  ppid:1      flags:0x00004006
[40.0] task:gone state:x    state:D stack:0     pid:901   tgid:901   ppid:1      flags:0x00004006
";
    let culprit = SleepCulprit::named_in(log)
        .unwrap()
        .with_processes_named(|process| (process == 4321).then(|| "rclone".to_string()));
    assert_eq!(
        culprit.told(),
        "rclone and gone state:x wouldn't pause for sleep"
    );
}

#[test]
fn a_freeze_cut_short_by_a_wake_event_names_nobody() {
    let log = "\
[20.0] Freezing user space processes aborted after 0.002 seconds (12 tasks refusing to freeze, wq_busy=0):
[20.1] task:kworker/3:1     state:I stack:0     pid:77    tgid:77    ppid:2      flags:0x00004208
";
    assert_eq!(after_a_suspend(log), None);
}

#[test]
fn a_device_that_failed_to_wake_is_named() {
    let log = "\
[30.0] usb 3-4: PM: failed to resume async: error -110
[30.1] nvme 0000:03:00.0: PM: pci_pm_resume returned 0 after 3000000 usecs
";
    assert_eq!(
        after_a_suspend(log),
        Some(("Device failed to wake", "usb (3-4) didn't come back".into()))
    );
}

#[test]
fn the_worst_culprit_of_a_sleep_is_the_one_named() {
    let stopped = "[1.0] xhci_hcd 0000:00:14.0: PM: failed to suspend async: error -5\n";
    let would_not_pause = a_failed_freeze_of(&["steam"]);
    let did_not_wake = "[30.0] usb 3-4: PM: failed to resume async: error -110\n";
    let slow = "[30.1] nvme 0000:03:00.0: PM: pci_pm_resume returned 0 after 3000000 usecs\n";
    let title_after = |lines: &[&str]| after_a_suspend(&lines.concat()).map(|(title, _)| title);
    assert_eq!(
        title_after(&[slow, did_not_wake, &would_not_pause, stopped]),
        Some("Couldn't sleep")
    );
    assert_eq!(
        after_a_suspend(&[slow, did_not_wake, &would_not_pause].concat()),
        Some(("Couldn't sleep", "steam wouldn't pause for sleep".into()))
    );
    assert_eq!(
        title_after(&[slow, did_not_wake]),
        Some("Device failed to wake")
    );
    assert_eq!(title_after(&[slow]), Some("Slow to wake"));
}

#[test]
fn a_device_without_a_driver_is_named_by_its_own_name() {
    let log = "[1.0]  serio0: PM: failed to suspend: error -5\n";
    assert_eq!(
        told(log),
        Some(("Couldn't sleep", "serio0 stopped the sleep".into()))
    );
}

#[test]
fn a_wake_under_ten_seconds_shows_tenths() {
    let took = |microseconds: u64| {
        let log = format!(
            "[1.0] nvme 0000:03:00.0: PM: pci_pm_resume returned 0 after {microseconds} usecs\n"
        );
        after_a_suspend(&log).unwrap().1
    };
    assert_eq!(took(2_449_000), "nvme (0000:03:00.0) took 2.4 s to wake");
    assert_eq!(took(9_960_000), "nvme (0000:03:00.0) took 10 s to wake");
}
