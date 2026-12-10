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
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FirmwareKeys {
    #[default]
    None,
    Microsoft,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MenuStep {
    Key(String),
    WaitS(u64),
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
    }
}
