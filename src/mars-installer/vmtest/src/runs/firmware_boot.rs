use std::thread;
use std::time::Duration;

use super::case_run::CaseRun;
use crate::findings::Findings;
use crate::matrix::FirmwareBoot;
use crate::matrix::FirmwareKeys;
use crate::matrix::MachineOptions;
use crate::matrix::MenuStep;
use crate::qemu::Machine;
use crate::qemu::VARS_TOOL;
use crate::qemu::has_vars_tool;
use crate::report::Verdict;

const UP_MARK: &str = "mars-vmtest: front end up";
const DOWN_MARK: &str = "mars-vmtest: front end down";
const FRONT_END_WAIT: Duration = Duration::from_secs(900);
const MENU_SETTLE: Duration = Duration::from_secs(2);

pub(crate) fn run(run: &mut CaseRun<'_>, boot: &FirmwareBoot) -> anyhow::Result<Verdict> {
    if boot.keys == FirmwareKeys::Microsoft {
        if !has_vars_tool() {
            return Ok(Verdict::Skipped(format!(
                "enrolling Microsoft's keys needs {VARS_TOOL} (virt-firmware) on this host"
            )));
        }
        run.enroll_microsoft_keys()?;
    }
    let options = MachineOptions {
        medium: boot.medium,
        ..MachineOptions::default()
    };
    let mut findings = Findings::default();
    let mut machine = run.boot_firmware(&options)?;
    walk_menu(&mut machine, &boot.menu)?;
    match machine
        .serial
        .wait_for(&[UP_MARK, DOWN_MARK], FRONT_END_WAIT)?
    {
        Some(0) => run.timings.mark("firmware_to_front_end", machine.started()),
        Some(_) => findings.note("the graphical installer didn't come up".to_owned()),
        None => findings.note(format!(
            "the live system said nothing on the serial line within {FRONT_END_WAIT:?}"
        )),
    }
    machine.screenshot("front-end")?;
    machine.cut_power()?;
    Ok(Verdict::Checked(findings))
}

fn walk_menu(machine: &mut Machine, menu: &[MenuStep]) -> anyhow::Result<()> {
    for (index, step) in menu.iter().enumerate() {
        match step {
            MenuStep::WaitS(seconds) => thread::sleep(Duration::from_secs(*seconds)),
            MenuStep::Key(key) => {
                machine.qmp().press(&[key.as_str()])?;
                thread::sleep(MENU_SETTLE);
            }
        }
        machine.screenshot(&format!("menu-{index:02}"))?;
    }
    Ok(())
}
