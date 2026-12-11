use super::installed::Installed;
use super::kernel_packages::KernelPackages;
use super::machine::Kernel;
use super::pci_function::{Group, PciFunction};

pub(super) const MODULE: &str = "nvidia";
pub(super) const BUILT_IN_MODULE: &str = "nouveau";
const VENDOR: u16 = 0x10de;
const FIRST_WITH_OPEN_MODULE: u16 = 0x1e00;
const VIDEO_DECODE: &str = "libva-nvidia-driver";
const LIB32_DRIVER: &str = "lib32-nvidia-utils";
const LIB32_LOADER: &str = "lib32-vulkan-icd-loader";

pub(super) const PACKAGES: KernelPackages = KernelPackages {
    prebuilt: prebuilt_for,
    dkms: "nvidia-open-dkms",
    carrying_the_module: &["nvidia-open", "nvidia-open-dkms", "nvidia-open-lts"],
};

#[must_use]
pub(super) fn is_nvidia_graphics(function: &PciFunction) -> bool {
    function.group == Group::Graphics && function.id.vendor == VENDOR
}

#[must_use]
pub(super) fn has_open_module(function: &PciFunction) -> bool {
    function.id.device >= FIRST_WITH_OPEN_MODULE
}

#[must_use]
pub(super) fn to_install(kernels: &[Kernel], installed: &Installed) -> Vec<String> {
    let mut names = PACKAGES.for_kernels(kernels);
    names.push(VIDEO_DECODE.to_string());
    if installed.has(LIB32_LOADER) {
        names.push(LIB32_DRIVER.to_string());
    }
    names
        .into_iter()
        .filter(|name| !installed.has(name))
        .collect()
}

#[must_use]
pub(super) fn to_remove(installed: &Installed) -> Vec<String> {
    PACKAGES
        .installed_module_packages(installed)
        .into_iter()
        .chain([VIDEO_DECODE, LIB32_DRIVER])
        .filter(|name| installed.has(name))
        .map(String::from)
        .collect()
}

#[must_use]
pub(super) fn wanted(name: &str) -> bool {
    PACKAGES.carrying_the_module.contains(&name) || name == VIDEO_DECODE || name == LIB32_DRIVER
}

fn prebuilt_for(kernel: &str) -> Option<&'static str> {
    match kernel {
        "linux" => Some("nvidia-open"),
        "linux-lts" => Some("nvidia-open-lts"),
        _ => None,
    }
}
