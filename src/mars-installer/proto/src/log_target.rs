use serde::Deserialize;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogTarget {
    pub device: String,
    pub label: Option<String>,
    pub size_bytes: u64,
    pub fs: LogFs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogFs {
    Vfat,
    Exfat,
    Ext4,
}
