use std::collections::BTreeMap;
use std::fs;
use std::time::Duration;

use anyhow::Context;
use mars_install_proto::PlanBody;
use serde_json::Value;

use super::case_run::AGENT_WAIT;
use super::case_run::CaseRun;
use crate::findings::Findings;
use crate::guest::standin_marker;
use crate::matrix::ExpectedInstall;
use crate::matrix::MachineOptions;
use crate::qemu::ENTER;
use crate::qemu::Machine;
use crate::qemu::chords;

pub(crate) const PROMPT_MARK: &str = "mars-vmtest: passphrase prompt";
pub(crate) const CHECKS_DONE_MARK: &str = "mars-vmtest: checks done";
const PROMPT_WAIT: Duration = Duration::from_mins(5);
const DESKTOP_WAIT: Duration = Duration::from_mins(15);
const NEIGHBOUR_WAIT: Duration = Duration::from_mins(3);
const POWER_DOWN_WAIT: Duration = Duration::from_mins(3);
const DEFAULT_LAYOUT: &str = "us";
const RUNNING: &str = "running";
const OUR_KEY_SLOTS: &str = "0,1";
const MAPPED_ROOT: &str = "/dev/mapper/root";
const CLEAN_EXIT: &str = "0";
const DEPTH_MODEL_PIN: &str =
    include_str!("../../../../mars-shell/core/daemon/src/modules/depth/model-pin");

pub(crate) struct Unlock {
    passphrase: String,
    layout: String,
}

impl Unlock {
    pub(crate) fn from_answers(answers: &[Value], encrypt: bool) -> anyhow::Result<Option<Self>> {
        if !encrypt {
            return Ok(None);
        }
        let of_kind = |kind: &str| answers.iter().find(|answer| answer["kind"] == kind);
        let passphrase = of_kind("disk_passphrase")
            .and_then(|answer| answer["value"].as_str())
            .context("an encrypted install needs a disk_passphrase answer")?;
        let layout = of_kind("keyboard")
            .and_then(|answer| answer["layout"].as_str())
            .unwrap_or(DEFAULT_LAYOUT);
        Ok(Some(Self {
            passphrase: passphrase.to_owned(),
            layout: layout.to_owned(),
        }))
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "each argument is a separate input of one call and no subset of them is passed around together"
)]
pub(crate) fn boot_and_check(
    run: &mut CaseRun<'_>,
    options: &MachineOptions,
    unlock: Option<&Unlock>,
    plan: &PlanBody,
    expected: &ExpectedInstall,
    findings: &mut Findings,
) -> anyhow::Result<()> {
    let mut machine = run.boot_disks(options)?;
    let started = machine.started();
    if let Some(unlock) = unlock {
        if machine
            .serial
            .wait_for(&[PROMPT_MARK], PROMPT_WAIT)?
            .is_none()
        {
            findings.note(format!(
                "the installed disk showed no passphrase prompt within {PROMPT_WAIT:?}"
            ));
            machine.screenshot("no-prompt")?;
            return Ok(());
        }
        run.timings.mark("installed_boot_to_prompt", started);
        type_line(&mut machine, &unlock.passphrase, &unlock.layout)?;
    }
    if machine
        .serial
        .wait_for(&[CHECKS_DONE_MARK], DESKTOP_WAIT)?
        .is_none()
    {
        findings.note(format!(
            "the installed system didn't finish starting within {DESKTOP_WAIT:?}"
        ));
        machine.screenshot("not-started")?;
        return Ok(());
    }
    run.timings.mark("installed_boot_to_desktop", started);
    machine.screenshot("installed")?;
    let facts = machine.serial.facts()?;
    fs::write(
        machine.logs().join("facts.json"),
        serde_json::to_vec_pretty(&facts)?,
    )?;
    check_facts(&facts, plan, expected, findings);
    machine.power_down(POWER_DOWN_WAIT)?;
    Ok(())
}

pub(crate) fn boot_neighbours(
    run: &mut CaseRun<'_>,
    options: &MachineOptions,
    labels: &[String],
    findings: &mut Findings,
) -> anyhow::Result<()> {
    for label in labels {
        let Some(standin) = run.fixture.spec.neighbours.get(label) else {
            findings.note(format!(
                "fixture {} names no stand-in for {label}",
                run.fixture.name
            ));
            continue;
        };
        let marker = standin_marker(standin);
        let mut live = run.boot_live(options)?;
        let mut agent = live.agent(AGENT_WAIT)?;
        let listing = agent.output("efibootmgr", AGENT_WAIT)?;
        let Some(number) = entry_number(&listing, label) else {
            findings.note(format!(
                "no firmware entry {label} to start after the install"
            ));
            continue;
        };
        agent.output(&format!("efibootmgr -q -n {number}"), AGENT_WAIT)?;
        agent.output("systemctl poweroff --no-block", AGENT_WAIT)?;
        if !live.wait_for_exit(POWER_DOWN_WAIT)? {
            anyhow::bail!("the live system didn't power off to start {label}");
        }
        drop(agent);
        drop(live);
        let mut disk = run.boot_disks(options)?;
        if disk
            .serial
            .wait_for(&[marker.as_str()], NEIGHBOUR_WAIT)?
            .is_none()
        {
            findings.note(format!(
                "{label} didn't start through BootNext after the install"
            ));
            disk.screenshot("neighbour")?;
        }
        disk.cut_power()?;
    }
    Ok(())
}

pub(crate) fn type_line(machine: &mut Machine, text: &str, layout: &str) -> anyhow::Result<()> {
    for chord in chords(text, layout)? {
        machine.qmp().press(&chord)?;
    }
    machine.qmp().press(&[ENTER])
}

fn check_facts(
    facts: &BTreeMap<String, String>,
    plan: &PlanBody,
    expected: &ExpectedInstall,
    findings: &mut Findings,
) {
    let fact = |key: &str| facts.get(key).map(String::as_str);
    if fact("system_state") != Some(RUNNING) {
        findings.note(format!(
            "the installed system is {:?}, failed units: {:?}",
            fact("system_state"),
            fact("failed_units")
        ));
    }
    if plan.encrypt {
        findings.expect_equal(
            "the root's source",
            &Some(MAPPED_ROOT),
            &fact("root_source"),
        );
        findings.expect_equal(
            "the root's LUKS UUID",
            &plan.luks_uuid.as_deref(),
            &fact("luks_uuid"),
        );
        findings.expect_equal(
            "the key slots at first start",
            &Some(OUR_KEY_SLOTS),
            &fact("keyslots"),
        );
    }
    findings.expect_equal("bootctl status", &Some(CLEAN_EXIT), &fact("bootctl_status"));
    findings.expect_equal("sbctl verify", &Some(CLEAN_EXIT), &fact("sbctl_verify"));
    findings.expect_equal(
        "the account's seeded depth model",
        &Some(pinned_model()),
        &fact("seeded_model").map(str::to_owned),
    );
    if let Some(secure_boot) = &expected.secure_boot {
        findings.expect_equal(
            "Secure Boot",
            &Some(secure_boot.as_str()),
            &fact("secure_boot"),
        );
    }
}

fn pinned_model() -> String {
    DEPTH_MODEL_PIN
        .split_whitespace()
        .take(3)
        .collect::<Vec<_>>()
        .join(" ")
}

fn entry_number(listing: &str, label: &str) -> Option<String> {
    listing.lines().find_map(|line| {
        let rest = line.strip_prefix("Boot")?;
        let (number, description) = rest.split_once(' ')?;
        let number = number.trim_end_matches('*');
        let description = description.split('\t').next()?.trim();
        (number.len() == 4 && description == label).then(|| number.to_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_are_found_by_their_label_in_efibootmgr_output() {
        let listing = "BootCurrent: 0001\nTimeout: 0 seconds\nBootOrder: 0003,0000\n\
                       Boot0000* Windows Boot Manager\tHD(1,GPT,ab,0x800,0x32000)/\\EFI\\Microsoft\\Boot\\bootmgfw.efi\n\
                       Boot0003* Mars\tHD(2,GPT,cd,0x800,0x400000)/\\EFI\\systemd\\systemd-bootx64.efi\n";
        assert_eq!(
            entry_number(listing, "Windows Boot Manager").as_deref(),
            Some("0000")
        );
        assert_eq!(entry_number(listing, "Mars").as_deref(), Some("0003"));
        assert_eq!(entry_number(listing, "Fedora"), None);
    }
}
