use super::kernel_packages::KernelPackages;
use super::pci_function::{Group, PciFunction};

pub(super) const WL_MODULE: &str = "wl";
const BROADCOM: u16 = 0x14e4;
const BRIDGE_ONLY: &str = "bcma-pci-bridge";
const ALIAS_PREFIX: &str = "alias ";
const WL_ONLY_DEVICES: [u16; 3] = [0x4365, 0x43a0, 0x43b1];

pub(super) const WL_PACKAGES: KernelPackages = KernelPackages {
    prebuilt: wl_prebuilt_for,
    dkms: "broadcom-wl-dkms",
    carrying_the_module: &["broadcom-wl", "broadcom-wl-dkms"],
};

#[must_use]
pub(super) fn wl_may_drive(function: &PciFunction) -> bool {
    function.group == Group::Network
        && function.id.vendor == BROADCOM
        && matches!(
            function.driver.as_deref(),
            None | Some(WL_MODULE | BRIDGE_ONLY)
        )
}

#[must_use]
pub(super) fn wl_drives(function: &PciFunction, modules_alias: impl Fn() -> String) -> bool {
    if !wl_may_drive(function) {
        return false;
    }
    if function.driver.as_deref() == Some(WL_MODULE) {
        return true;
    }
    let wl_only = WL_ONLY_DEVICES.contains(&function.id.device);
    wl_only
        || (function.driver.is_none() && !any_alias_matches(&modules_alias(), &function.modalias))
}

#[must_use]
pub(super) fn any_alias_matches(modules_alias: &str, modalias: &str) -> bool {
    !modalias.is_empty()
        && modules_alias
            .lines()
            .filter_map(|line| line.strip_prefix(ALIAS_PREFIX))
            .filter_map(|line| line.split_whitespace().next())
            .any(|pattern| glob_matches(pattern.as_bytes(), modalias.as_bytes()))
}

fn glob_matches(pattern: &[u8], text: &[u8]) -> bool {
    let (mut at_pattern, mut at_text) = (0, 0);
    let mut last_star: Option<(usize, usize)> = None;
    while at_text < text.len() {
        match pattern.get(at_pattern) {
            Some(b'*') => {
                last_star = Some((at_pattern, at_text));
                at_pattern += 1;
            }
            Some(wanted) if *wanted == b'?' || *wanted == text[at_text] => {
                at_pattern += 1;
                at_text += 1;
            }
            _ => {
                let Some((star, matched_until)) = last_star else {
                    return false;
                };
                at_pattern = star + 1;
                at_text = matched_until + 1;
                last_star = Some((star, matched_until + 1));
            }
        }
    }
    pattern[at_pattern..].iter().all(|byte| *byte == b'*')
}

fn wl_prebuilt_for(kernel: &str) -> Option<&'static str> {
    (kernel == "linux").then_some("broadcom-wl")
}
