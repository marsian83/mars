use std::sync::Arc;

use mars_install_proto::CopilotKey;
use mars_install_proto::Secret;

pub struct FinalAnswers {
    pub keyboard: KeyboardChoice,
    pub locale: String,
    pub zone: String,
    pub hostname: String,
    pub user: UserAccount,
    pub theme: Option<String>,
    pub wifi_ssid: Option<String>,
    pub secure_boot_after_first_start: bool,
    pub copilot_key: Option<CopilotKey>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyboardChoice {
    pub layout: String,
    pub variant: String,
    pub keymap: String,
}

pub struct UserAccount {
    pub name: String,
    pub full_name: String,
    pub password: Arc<Secret>,
}
