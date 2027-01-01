use std::collections::HashSet;

use mars_redaction::Redaction;
use serde_json::{Value, json};

use super::devices::{self, Device};
use super::facts::{Facts, Kept};
use super::firmware_gaps;
use super::kernel_lines::{self, Start};
use super::nvidia;
use super::places::Places;
use super::trial_file::{OffReason, TrialStage};
use crate::mailbox::CmdError;
use crate::modules::about::report::{KEPT_WORDS, private_words};
use crate::modules::about::{self, software};

const NO_DRIVER: &str = "no driver";
const UNKNOWN: &str = "unknown";
const LOG_UNREADABLE: &str = "Nothing to read. This account may not be allowed to read it.";
const NO_EARLIER_LOG: &str = "Nothing is kept from it.";
const NOTHING_LOGGED: &str = "No warnings about these parts.";

#[derive(Debug, Default)]
pub(super) struct Header {
    pub(super) computer: Option<String>,
    pub(super) mars: Option<String>,
    pub(super) linux: Option<String>,
}

#[derive(Debug, Default)]
pub(super) struct KernelLog {
    pub(super) this_start: Option<String>,
    pub(super) previous_start: Option<String>,
}

pub(super) async fn answer(places: Places) -> Result<Value, CmdError> {
    let mars = mars_version(&software::mars_json().await);
    let private = private_words::read(&places.system("/")).await.words;
    let text = tokio::task::spawn_blocking(move || {
        let missing_firmware = firmware_gaps::devices_missing_firmware();
        let facts = Facts::read(&places, true, missing_firmware, Kept::default());
        let header = Header {
            computer: about::model(&places.system("/")),
            mars,
            linux: software::kernel_release(),
        };
        let log = KernelLog {
            this_start: kernel_lines::warnings(Start::This),
            previous_start: went_back(&facts)
                .then(|| kernel_lines::warnings(Start::Previous))
                .flatten(),
        };
        text(&facts, &header, &log, &Redaction::new(&private, KEPT_WORDS))
    })
    .await
    .map_err(|error| CmdError::new("failed", error.to_string()))?;
    Ok(json!({"text": text}))
}

#[must_use]
pub(super) fn text(
    facts: &Facts,
    header: &Header,
    log: &KernelLog,
    redaction: &Redaction,
) -> String {
    let devices = devices::devices(facts);
    let known = |value: &Option<String>| value.clone().unwrap_or_else(|| UNKNOWN.to_string());
    let mut lines = vec![
        format!("Computer: {}", known(&header.computer)),
        format!("Mars: {}", known(&header.mars)),
        format!("Linux: {}", known(&header.linux)),
    ];
    lines.extend(
        devices
            .iter()
            .map(|device| redaction.redact(&device_line(facts, device))),
    );
    lines.extend(trial_line(facts));
    lines.extend(packages_line(facts));
    let modules = modules(&devices);
    for (heading, kernel_lines, unread) in [
        (
            "From the system log",
            Some(log.this_start.as_deref()),
            LOG_UNREADABLE,
        ),
        (
            "From the system log, the start before",
            went_back(facts).then_some(log.previous_start.as_deref()),
            NO_EARLIER_LOG,
        ),
    ] {
        if let Some(kernel_lines) = kernel_lines {
            let said = kernel_lines.map_or(unread.to_string(), |kernel_lines| {
                log_words(kernel_lines, &modules, redaction)
            });
            lines.push(format!("\n{heading}:\n{said}"));
        }
    }
    lines.join("\n")
}

fn log_words(kernel_lines: &str, modules: &HashSet<String>, redaction: &Redaction) -> String {
    let lines = kernel_lines::about_modules(kernel_lines, modules, redaction);
    if lines.is_empty() {
        NOTHING_LOGGED.to_string()
    } else {
        lines.join("\n")
    }
}

fn device_line(facts: &Facts, device: &Device) -> String {
    let module = device.module.as_deref().unwrap_or(NO_DRIVER);
    let version = facts
        .loaded
        .nvidia_version
        .as_deref()
        .filter(|_| module == nvidia::MODULE)
        .map(|version| format!(" {version}"))
        .unwrap_or_default();
    let asleep = if facts.graphics.is_asleep(&device.id) {
        ", asleep"
    } else {
        ""
    };
    format!(
        "{}: {}: {module}{version}{asleep}",
        device.about(),
        device.name
    )
}

fn trial_line(facts: &Facts) -> Option<String> {
    let words = match (facts.trial_stage(), &facts.trial.off) {
        (Some(TrialStage::ToRestart), _) => "installed, waiting for a restart".to_string(),
        (Some(TrialStage::Running), _) => "on trial, running".to_string(),
        (Some(TrialStage::NotRunning), _) => "on trial, didn't start".to_string(),
        (None, Some(off)) => match off.why {
            OffReason::Unkept => "turned off: not kept".to_string(),
            OffReason::SessionFailed => "turned off: the desktop couldn't start".to_string(),
            OffReason::ByHand => "turned off by hand".to_string(),
            OffReason::NoModule => format!(
                "turned off: no module for Linux {}",
                off.kernel.as_deref().unwrap_or(UNKNOWN)
            ),
        },
        (None, None) => return None,
    };
    Some(format!("NVIDIA's driver: {words}"))
}

fn packages_line(facts: &Facts) -> Option<String> {
    let mut packages: Vec<String> = facts
        .installed
        .versions()
        .map(|(name, version)| format!("{name} {version}"))
        .collect();
    packages.sort();
    (!packages.is_empty()).then(|| format!("Packages: {}", packages.join(", ")))
}

fn modules(devices: &[Device]) -> HashSet<String> {
    let mut modules: HashSet<String> = devices
        .iter()
        .filter_map(|device| device.module.clone())
        .collect();
    if modules.contains(nvidia::MODULE) || modules.contains(nvidia::BUILT_IN_MODULE) {
        modules.extend([nvidia::MODULE, nvidia::BUILT_IN_MODULE].map(String::from));
    }
    modules
}

fn went_back(facts: &Facts) -> bool {
    facts
        .trial
        .off
        .as_ref()
        .is_some_and(|off| matches!(off.why, OffReason::Unkept | OffReason::SessionFailed))
}

fn mars_version(mars: &Value) -> Option<String> {
    let version = mars["version"].as_str()?;
    let changed = mars["changes"].as_bool().unwrap_or_default();
    Some(if changed {
        format!("{version}, changed")
    } else {
        version.to_string()
    })
}
