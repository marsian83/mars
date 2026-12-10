use serde::Deserialize;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogKeyboard {
    pub layout: String,
    #[serde(default)]
    pub variant: String,
    pub name: String,
    pub console_keymap: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogZone {
    pub id: String,
    pub country_code: String,
}
