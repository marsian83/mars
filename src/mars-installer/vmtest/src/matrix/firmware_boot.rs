use serde::Deserialize;

use super::machine_options::Medium;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FirmwareBoot {
    pub(crate) name: String,
    pub(crate) tier: u8,
    pub(crate) fixture: String,
    pub(crate) medium: Medium,
    #[serde(default)]
    pub(crate) keys: FirmwareKeys,
    #[serde(default)]
    pub(crate) menu: Vec<MenuStep>,
    #[serde(default)]
    pub(crate) install: Option<ReleaseInstall>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FirmwareKeys {
    #[default]
    None,
    Microsoft,
    MicrosoftWithMok,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MenuStep {
    Key(String),
    Type(String),
    WaitS(u64),
    WaitFor(String),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReleaseInstall {
    pub(crate) steps: Vec<MenuStep>,
    #[serde(default)]
    pub(crate) passphrase: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_menu_reads_keys_and_waits_in_order() {
        let boot: FirmwareBoot = toml::from_str(
            r#"
name = "firmware-mok"
tier = 3
fixture = "blank-64g"
medium = "usb"
keys = "microsoft"
menu = [{ wait_s = 30 }, { key = "ret" }]
"#,
        )
        .unwrap();
        assert_eq!(boot.keys, FirmwareKeys::Microsoft);
        assert_eq!(
            boot.menu,
            [MenuStep::WaitS(30), MenuStep::Key("ret".to_owned())]
        );
        assert!(boot.install.is_none());
    }

    #[test]
    fn a_release_install_reads_its_steps_and_passphrase() {
        let boot: FirmwareBoot = toml::from_str(
            r#"
name = "release-install"
tier = 2
fixture = "blank-64g"
medium = "usb"
keys = "microsoft_with_mok"
install = { passphrase = "plain test words", steps = [
    { wait_for = "front end up" },
    { key = "ret" },
    { type = "ERASE" },
] }
"#,
        )
        .unwrap();
        assert_eq!(boot.keys, FirmwareKeys::MicrosoftWithMok);
        let install = boot.install.unwrap();
        assert_eq!(install.passphrase.as_deref(), Some("plain test words"));
        assert_eq!(
            install.steps,
            [
                MenuStep::WaitFor("front end up".to_owned()),
                MenuStep::Key("ret".to_owned()),
                MenuStep::Type("ERASE".to_owned()),
            ]
        );
    }
}
