use std::collections::BTreeMap;

use anyhow::Context;

use crate::findings::Findings;
use crate::hex;
use crate::matrix::FirmwareOutcome;

const ATTRIBUTE_BYTES: usize = 4;
const DESCRIPTION_AT: usize = 6;
const BOOT_ORDER: &str = "BootOrder";
const MARS_ENTRY_LABEL: &str = "Mars";
const FIRMWARE_MADE: [u8; 16] = [
    0x4e, 0xac, 0x08, 0x81, 0x11, 0x9f, 0x59, 0x4d, 0x85, 0x0e, 0xe2, 0x1a, 0x52, 0x2c, 0x59, 0xb2,
];

pub(crate) struct BootEntry {
    pub(crate) raw: String,
    pub(crate) description: String,
    firmware_made: bool,
}

pub(crate) struct BootVariables {
    pub(crate) entries: BTreeMap<u16, BootEntry>,
    pub(crate) order: Vec<u16>,
}

impl BootVariables {
    pub(crate) fn parse(variables: &BTreeMap<String, String>) -> anyhow::Result<Self> {
        let mut entries = BTreeMap::new();
        for (name, raw) in variables {
            let Some(number) = boot_number(name) else {
                continue;
            };
            let bytes = hex::decode(raw)?;
            let data = bytes.get(ATTRIBUTE_BYTES..).unwrap_or_default();
            let (description, firmware_made) =
                load_option(data).with_context(|| format!("reading {name}"))?;
            entries.insert(
                number,
                BootEntry {
                    raw: raw.clone(),
                    description,
                    firmware_made,
                },
            );
        }
        let order = match variables.get(BOOT_ORDER) {
            Some(raw) => hex::decode(raw)?
                .get(ATTRIBUTE_BYTES..)
                .unwrap_or_default()
                .chunks_exact(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .collect(),
            None => Vec::new(),
        };
        Ok(Self { entries, order })
    }

    pub(crate) fn numbered(&self, description: &str) -> Option<u16> {
        self.kept()
            .find(|(_, entry)| entry.description == description)
            .map(|(number, _)| number)
    }

    pub(crate) fn first_kept(&self) -> Option<&BootEntry> {
        self.order
            .iter()
            .filter_map(|number| self.entries.get(number))
            .find(|entry| !entry.firmware_made)
    }

    fn kept(&self) -> impl Iterator<Item = (u16, &BootEntry)> {
        self.entries
            .iter()
            .filter(|(_, entry)| !entry.firmware_made)
            .map(|(number, entry)| (*number, entry))
    }
}

pub(crate) fn compare(
    before: &BootVariables,
    after: &BootVariables,
    outcome: FirmwareOutcome,
    findings: &mut Findings,
) {
    for (number, entry) in before.kept() {
        match after.entries.get(&number) {
            Some(now) if now.raw == entry.raw => {}
            Some(_) => findings.note(format!("Boot{number:04X} ({}) changed", entry.description)),
            None => findings.note(format!("Boot{number:04X} ({}) is gone", entry.description)),
        }
    }
    let added: Vec<(u16, &BootEntry)> = after
        .kept()
        .filter(|(number, _)| !before.entries.contains_key(number))
        .collect();
    let names: Vec<&str> = added
        .iter()
        .map(|(_, entry)| entry.description.as_str())
        .collect();
    match (outcome, added.as_slice()) {
        (FirmwareOutcome::NoEntry, []) => {}
        (FirmwareOutcome::NoEntry, _) => {
            findings.note(format!("firmware entries were added: {names:?}"))
        }
        (FirmwareOutcome::MarsFirst, [(number, entry)])
            if entry.description == MARS_ENTRY_LABEL =>
        {
            if after.order.first() != Some(number) {
                findings.note(format!(
                    "Boot{number:04X} (Mars) isn't first in BootOrder {:04X?}",
                    after.order
                ));
            }
        }
        (FirmwareOutcome::MarsFirst, _) => findings.note(format!(
            "expected one new entry named Mars, found {names:?}"
        )),
    }
    let kept_order: Vec<u16> = before
        .order
        .iter()
        .copied()
        .filter(|number| {
            before.kept().any(|(kept, _)| kept == *number) && after.entries.contains_key(number)
        })
        .collect();
    if !is_subsequence(&kept_order, &after.order) {
        findings.note(format!(
            "the other entries' order changed: {kept_order:04X?} before, BootOrder {:04X?} after",
            after.order
        ));
    }
}

fn boot_number(name: &str) -> Option<u16> {
    let digits = name.strip_prefix("Boot")?;
    if digits.len() != 4 {
        return None;
    }
    u16::from_str_radix(digits, 16).ok()
}

fn load_option(data: &[u8]) -> anyhow::Result<(String, bool)> {
    let length = data
        .get(4..DESCRIPTION_AT)
        .context("a load option too short for its header")?;
    let path_bytes = usize::from(u16::from_le_bytes([length[0], length[1]]));
    let mut units = Vec::new();
    let mut at = DESCRIPTION_AT;
    loop {
        let pair = data
            .get(at..at + 2)
            .context("a description without its end")?;
        at += 2;
        let unit = u16::from_le_bytes([pair[0], pair[1]]);
        if unit == 0 {
            break;
        }
        units.push(unit);
    }
    let optional = data.get(at + path_bytes..).unwrap_or_default();
    Ok((String::from_utf16_lossy(&units), optional == FIRMWARE_MADE))
}

fn is_subsequence(wanted: &[u16], within: &[u16]) -> bool {
    let mut rest = within.iter();
    wanted
        .iter()
        .all(|number| rest.any(|candidate| candidate == number))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(description: &str, optional: &[u8]) -> String {
        let mut data = vec![7, 0, 0, 0, 1, 0, 0, 0, 4, 0];
        data.extend(
            description
                .encode_utf16()
                .chain([0])
                .flat_map(u16::to_le_bytes),
        );
        data.extend([0x7f, 0xff, 0x04, 0x00]);
        data.extend_from_slice(optional);
        hex::encode(&data)
    }

    fn order(numbers: &[u16]) -> String {
        let mut data = vec![7, 0, 0, 0];
        data.extend(numbers.iter().flat_map(|number| number.to_le_bytes()));
        hex::encode(&data)
    }

    fn variables(pairs: &[(&str, String)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(name, raw)| ((*name).to_owned(), raw.clone()))
            .collect()
    }

    #[test]
    fn a_new_mars_entry_first_and_everything_else_kept_passes() {
        let windows = entry("Windows Boot Manager", b"WINDOWS");
        let disk = entry("UEFI QEMU HARDDISK", &FIRMWARE_MADE);
        let before = variables(&[
            ("Boot0000", windows.clone()),
            ("Boot0001", disk),
            ("BootOrder", order(&[0, 1])),
        ]);
        let after = variables(&[
            ("Boot0000", windows),
            ("Boot0003", entry("Mars", b"")),
            ("BootOrder", order(&[3, 0])),
        ]);
        let mut findings = Findings::default();
        compare(
            &BootVariables::parse(&before).unwrap(),
            &BootVariables::parse(&after).unwrap(),
            FirmwareOutcome::MarsFirst,
            &mut findings,
        );
        assert!(findings.is_empty(), "{findings:?}");
    }

    #[test]
    fn a_changed_neighbour_entry_and_a_missing_mars_entry_are_both_reported() {
        let before = variables(&[("Boot0000", entry("Windows Boot Manager", b"A"))]);
        let after = variables(&[("Boot0000", entry("Windows Boot Manager", b"B"))]);
        let mut findings = Findings::default();
        compare(
            &BootVariables::parse(&before).unwrap(),
            &BootVariables::parse(&after).unwrap(),
            FirmwareOutcome::MarsFirst,
            &mut findings,
        );
        assert_eq!(findings.len(), 2, "{findings:?}");
    }
}
