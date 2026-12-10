use serde::Deserialize;

const DEFAULT_MEMORY_MIB: u32 = 3072;
const DEFAULT_CPUS: u32 = 2;
const DEFAULT_CPU: &str = "host";

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MachineOptions {
    #[serde(default = "default_memory")]
    pub(crate) memory_mib: u32,
    #[serde(default = "default_cpus")]
    pub(crate) cpus: u32,
    #[serde(default = "default_cpu")]
    pub(crate) cpu: String,
    #[serde(default)]
    pub(crate) graphics: Graphics,
    #[serde(default)]
    pub(crate) kernel_words: Vec<String>,
    #[serde(default)]
    pub(crate) tpm: bool,
    #[serde(default)]
    pub(crate) medium: Medium,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Graphics {
    Std,
    #[default]
    Virtio,
    VirtioGl,
    Qxl,
    Vmware,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Medium {
    #[default]
    Usb,
    Cdrom,
}

impl Default for MachineOptions {
    fn default() -> Self {
        Self {
            memory_mib: DEFAULT_MEMORY_MIB,
            cpus: DEFAULT_CPUS,
            cpu: DEFAULT_CPU.to_owned(),
            graphics: Graphics::default(),
            kernel_words: Vec::new(),
            tpm: false,
            medium: Medium::default(),
        }
    }
}

fn default_memory() -> u32 {
    DEFAULT_MEMORY_MIB
}

fn default_cpus() -> u32 {
    DEFAULT_CPUS
}

fn default_cpu() -> String {
    DEFAULT_CPU.to_owned()
}
