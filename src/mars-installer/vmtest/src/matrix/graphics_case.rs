use serde::Deserialize;

use super::machine_options::Graphics;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GraphicsCase {
    pub(crate) name: String,
    pub(crate) tier: u8,
    pub(crate) fixture: String,
    pub(crate) device: Graphics,
    #[serde(default)]
    pub(crate) kernel_words: Vec<String>,
    pub(crate) front_end: FrontEnd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FrontEnd {
    Gui,
    Text,
}

impl FrontEnd {
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Gui => "gui",
            Self::Text => "text",
        }
    }
}
