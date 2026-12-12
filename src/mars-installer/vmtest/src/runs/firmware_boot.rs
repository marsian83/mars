use std::thread;
use std::time::Duration;

use super::case_run::CaseRun;
use super::installed_boot::CHECKS_DONE_MARK;
use super::installed_boot::PROMPT_MARK;
use super::installed_boot::type_line;
use mars_install_proto::Step;

use crate::findings::Findings;
use crate::host::on_path;
use crate::matrix::FirmwareBoot;
use crate::matrix::FirmwareKeys;
use crate::matrix::MachineOptions;
use crate::matrix::MenuStep;
use crate::matrix::ReleaseInstall;
use crate::matrix::Stick;
use crate::matrix::Tamper;
use crate::qemu::DOWNLOAD_TOOL;
use crate::qemu::LAYOUT_TOOL;
use crate::qemu::Machine;
use crate::qemu::VARS_TOOL;
use crate::qemu::cached_release;
use crate::qemu::chords;
use crate::qemu::download_release;
use crate::qemu::has_tamper_tools;
use crate::qemu::has_vars_tool;
use crate::qemu::release_name;
use crate::report::Verdict;

const UP_MARK: &str = "mars-vmtest: front end up";
const DOWN_MARK: &str = "mars-vmtest: front end down";
const SHIM_REFUSED_MARK: &str = "Verification failed";
const REFUSED_MARK: &str = "Mars couldn't find its start-up files";
const DONE_WORD: &str = "done";
const FAILED_WORD: &str = "failed:";
const FRONT_END_WAIT: Duration = Duration::from_mins(15);
const REFUSAL_WAIT: Duration = Duration::from_mins(5);
const STEP_MARK_WAIT: Duration = Duration::from_mins(5);
const INSTALL_WAIT: Duration = Duration::from_hours(1);
const PROMPT_WAIT: Duration = Duration::from_mins(5);
const INSTALLED_START_WAIT: Duration = Duration::from_mins(15);
const POWER_DOWN_WAIT: Duration = Duration::from_mins(3);
const MENU_SETTLE: Duration = Duration::from_secs(2);
const TYPING_LAYOUT: &str = "us";
const CHORD_JOIN: char = '+';
const RUNNING: &str = "running";
const SECURE_BOOT_ON: &str = "on";
const SECURE_BOOT_OFF: &str = "off";

pub(crate) fn run(run: &mut CaseRun<'_>, boot: &FirmwareBoot) -> anyhow::Result<Verdict> {
    if let Some(why) = set_up_firmware(run, boot.keys)? {
        return Ok(Verdict::Skipped(why));
    }
    if let Some(why) = set_up_medium(run, boot)? {
        return Ok(Verdict::Skipped(why));
    }
    let options = MachineOptions {
        medium: boot.medium,
        ..MachineOptions::default()
    };
    if boot.tamper.is_some() {
        return refused(run, &options);
    }
    front_end(run, boot, &options)
}

fn set_up_firmware(run: &mut CaseRun<'_>, keys: FirmwareKeys) -> anyhow::Result<Option<String>> {
    if keys != FirmwareKeys::None {
        if !has_vars_tool() {
            return Ok(Some(format!(
                "enrolling Microsoft's keys needs {VARS_TOOL} (virt-firmware) on this host"
            )));
        }
        run.enroll_microsoft_keys()?;
    }
    if keys == FirmwareKeys::MicrosoftWithMok {
        run.enroll_mok_from_medium()?;
    }
    Ok(None)
}

fn set_up_medium(run: &mut CaseRun<'_>, boot: &FirmwareBoot) -> anyhow::Result<Option<String>> {
    match (boot.stick, boot.tamper) {
        (Some(Stick::Ventoy), _) => {
            let release = match cached_release(&run.workspace.cache)? {
                Some(release) => release,
                None if on_path(DOWNLOAD_TOOL) => download_release(&run.workspace.cache)?,
                None => {
                    return Ok(Some(format!(
                        "a Ventoy stick needs {} in the cache or {DOWNLOAD_TOOL} to fetch it",
                        release_name()
                    )));
                }
            };
            run.make_ventoy_stick(&release)?;
        }
        (Some(Stick::FileCopy), _) => run.make_file_copy_stick()?,
        (None, Some(Tamper::BootImage)) => {
            if !has_tamper_tools() {
                return Ok(Some(format!(
                    "tampering with the medium needs {LAYOUT_TOOL} (libisoburn) and qemu-io (qemu-img) on this host"
                )));
            }
            run.tamper_boot_image()?;
        }
        (None, None) => {}
    }
    Ok(None)
}

fn front_end(
    run: &mut CaseRun<'_>,
    boot: &FirmwareBoot,
    options: &MachineOptions,
) -> anyhow::Result<Verdict> {
    let mut findings = Findings::default();
    let mut machine = run.boot_firmware(options)?;
    walk(&mut machine, "menu", &boot.menu, &mut findings)?;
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
    match &boot.install {
        Some(install) if findings.is_empty() => {
            if install_through_keys(run, &mut machine, install, &mut findings)? {
                if install.turn_secure_boot_off {
                    run.turn_secure_boot_off()?;
                }
                let secure_boot = if boot.keys == FirmwareKeys::None || install.turn_secure_boot_off
                {
                    SECURE_BOOT_OFF
                } else {
                    SECURE_BOOT_ON
                };
                boot_installed(run, options, install, secure_boot, &mut findings)?;
            }
        }
        _ => machine.cut_power()?,
    }
    Ok(Verdict::Checked(findings))
}

fn refused(run: &mut CaseRun<'_>, options: &MachineOptions) -> anyhow::Result<Verdict> {
    let mut findings = Findings::default();
    let mut machine = run.boot_firmware(options)?;
    let outcomes = [REFUSED_MARK, UP_MARK, DOWN_MARK];
    let mut said = machine.serial.wait_for(
        &[REFUSED_MARK, UP_MARK, DOWN_MARK, SHIM_REFUSED_MARK],
        REFUSAL_WAIT,
    )?;
    if said == Some(outcomes.len()) {
        run.timings
            .mark("firmware_to_shim_refusal", machine.started());
        said = machine.serial.wait_for(&outcomes, REFUSAL_WAIT)?;
    }
    match said {
        Some(0) => run.timings.mark("firmware_to_refusal", machine.started()),
        Some(_) => findings.note("the tampered boot image started".to_owned()),
        None => findings.note(format!(
            "GRUB never said {REFUSED_MARK:?} on the serial line within {REFUSAL_WAIT:?}"
        )),
    }
    machine.screenshot("refused")?;
    machine.cut_power()?;
    Ok(Verdict::Checked(findings))
}

fn install_through_keys(
    run: &mut CaseRun<'_>,
    machine: &mut Machine,
    install: &ReleaseInstall,
    findings: &mut Findings,
) -> anyhow::Result<bool> {
    let started = machine.started();
    if !walk(machine, "install", &install.steps, findings)? {
        machine.cut_power()?;
        return Ok(false);
    }
    let before_the_end = machine.serial.read_so_far();
    let finished = machine.serial.wait_for_line(install_end, INSTALL_WAIT)?;
    machine.screenshot("install-end")?;
    match finished {
        Some(InstallEnd::Installed) => {
            run.timings.mark("firmware_to_installed", started);
            machine.serial.read_again_from(before_the_end);
            if !walk(machine, "installed", &install.once_installed, findings)? {
                machine.cut_power()?;
                return Ok(false);
            }
        }
        Some(InstallEnd::Failed) => {
            findings.note("the install failed (its log is in serial.log)".to_owned());
            machine.cut_power()?;
            return Ok(false);
        }
        None => {
            findings.note(format!("the install didn't finish within {INSTALL_WAIT:?}"));
            machine.cut_power()?;
            return Ok(false);
        }
    }
    machine.power_down(POWER_DOWN_WAIT)?;
    Ok(true)
}

#[derive(Debug, PartialEq, Eq)]
enum InstallEnd {
    Installed,
    Failed,
}

fn install_end(line: &str) -> Option<InstallEnd> {
    let words: Vec<&str> = line.split_whitespace().collect();
    words.windows(3).find_map(|window| {
        let [seconds, step, verdict] = window else {
            return None;
        };
        let seconds = seconds.strip_prefix('\u{1b}').map_or(*seconds, |rest| {
            rest.split_once('m').map_or(rest, |(_, after)| after)
        });
        if seconds.is_empty() || !seconds.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let step = Step::ALL
            .into_iter()
            .find(|known| step_name(*known).as_deref() == Some(*step))?;
        match *verdict {
            DONE_WORD if step == Step::Finalize => Some(InstallEnd::Installed),
            FAILED_WORD => Some(InstallEnd::Failed),
            _ => None,
        }
    })
}

fn step_name(step: Step) -> Option<String> {
    match serde_json::to_value(step) {
        Ok(serde_json::Value::String(name)) => Some(name),
        _ => None,
    }
}

fn boot_installed(
    run: &mut CaseRun<'_>,
    options: &MachineOptions,
    install: &ReleaseInstall,
    secure_boot: &str,
    findings: &mut Findings,
) -> anyhow::Result<()> {
    let mut machine = run.boot_disks(options)?;
    let started = machine.started();
    if let Some(passphrase) = &install.passphrase {
        if machine
            .serial
            .wait_for(&[PROMPT_MARK], PROMPT_WAIT)?
            .is_none()
        {
            findings.note(format!(
                "the installed disk showed no passphrase prompt within {PROMPT_WAIT:?}"
            ));
            machine.screenshot("no-prompt")?;
            machine.cut_power()?;
            return Ok(());
        }
        type_line(&mut machine, passphrase, TYPING_LAYOUT)?;
    }
    if machine
        .serial
        .wait_for(&[CHECKS_DONE_MARK], INSTALLED_START_WAIT)?
        .is_none()
    {
        findings.note(format!(
            "the installed system didn't finish starting within {INSTALLED_START_WAIT:?}"
        ));
        machine.screenshot("not-started")?;
        machine.cut_power()?;
        return Ok(());
    }
    run.timings.mark("installed_boot_to_desktop", started);
    machine.screenshot("installed")?;
    let facts = machine.serial.facts()?;
    let fact = |key: &str| facts.get(key).map(String::as_str);
    if fact("system_state") != Some(RUNNING) {
        findings.note(format!(
            "the installed system is {:?}, failed units: {:?}",
            fact("system_state"),
            fact("failed_units")
        ));
    }
    if fact("secure_boot") != Some(secure_boot) {
        findings.note(format!(
            "the installed system started with Secure Boot {:?}, not {secure_boot}",
            fact("secure_boot")
        ));
    }
    machine.power_down(POWER_DOWN_WAIT)?;
    Ok(())
}

fn walk(
    machine: &mut Machine,
    name: &str,
    steps: &[MenuStep],
    findings: &mut Findings,
) -> anyhow::Result<bool> {
    for (index, step) in steps.iter().enumerate() {
        match step {
            MenuStep::WaitS(seconds) => thread::sleep(Duration::from_secs(*seconds)),
            MenuStep::Key(key) => {
                let chord: Vec<&str> = key.split(CHORD_JOIN).collect();
                machine.qmp().press(&chord)?;
                thread::sleep(MENU_SETTLE);
            }
            MenuStep::Type(text) => {
                for chord in chords(text, TYPING_LAYOUT)? {
                    machine.qmp().press(&chord)?;
                }
                thread::sleep(MENU_SETTLE);
            }
            MenuStep::WaitFor(mark) => {
                let said = machine.serial.wait_for(&[mark.as_str()], STEP_MARK_WAIT)?;
                if said.is_none() {
                    machine.screenshot(&format!("{name}-{index:02}"))?;
                    findings.note(format!(
                        "{name} step {index}: the serial line never said {mark:?} within {STEP_MARK_WAIT:?}"
                    ));
                    return Ok(false);
                }
            }
        }
        machine.screenshot(&format!("{name}-{index:02}"))?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_step_lines_end_the_install() {
        assert_eq!(
            install_end("1765400000 finalize done"),
            Some(InstallEnd::Installed)
        );
        assert_eq!(
            install_end("\u{1b}[0m1765400000 write_image failed: ToolFailed | io"),
            Some(InstallEnd::Failed)
        );
        assert_eq!(
            install_end("1765400000 write_image failed: ToolFailed | io"),
            Some(InstallEnd::Failed)
        );
        assert_eq!(install_end("1765400000 keys done"), None);
        assert_eq!(install_end("finishing failed: no disk"), None);
        assert_eq!(
            install_end("systemd: mars-foo.service failed: exit-code"),
            None
        );
        assert_eq!(install_end("1765400000 finalize started"), None);
    }
}
