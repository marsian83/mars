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
    #[serde(default)]
    pub(crate) tamper: Option<Tamper>,
    #[serde(default)]
    pub(crate) stick: Option<Stick>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Stick {
    Ventoy,
    FileCopy,
}

impl FirmwareBoot {
    pub(crate) fn validate(&self) -> anyhow::Result<()> {
        if self.tamper.is_some()
            && (self.keys != FirmwareKeys::MicrosoftWithMok
                || !self.menu.is_empty()
                || self.install.is_some()
                || self.stick.is_some())
        {
            anyhow::bail!(
                "{} tampers with the medium: it needs keys = \"microsoft_with_mok\" (so only the tampering can stop it) and no menu, install or stick",
                self.name
            );
        }
        if self.stick.is_some() && self.medium != Medium::Usb {
            anyhow::bail!(
                "{} starts from a USB stick made for the run: it needs medium = \"usb\"",
                self.name
            );
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Tamper {
    BootImage,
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
    #[serde(default)]
    pub(crate) once_installed: Vec<MenuStep>,
    #[serde(default)]
    pub(crate) turn_secure_boot_off: bool,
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
        assert!(boot.tamper.is_none());
        assert!(boot.stick.is_none());
    }

    #[test]
    fn a_stick_boot_names_its_stick() {
        let boot: FirmwareBoot = toml::from_str(
            r#"
name = "ventoy"
tier = 3
fixture = "blank-64g"
medium = "usb"
stick = "ventoy"
"#,
        )
        .unwrap();
        assert_eq!(boot.stick, Some(Stick::Ventoy));
        assert_eq!(boot.keys, FirmwareKeys::None);
        boot.validate().unwrap();
        let copy: FirmwareBoot = toml::from_str(
            r#"
name = "file-copy"
tier = 2
fixture = "blank-64g"
medium = "cdrom"
keys = "microsoft_with_mok"
stick = "file_copy"
"#,
        )
        .unwrap();
        assert_eq!(copy.stick, Some(Stick::FileCopy));
        assert!(copy.validate().is_err());
    }

    #[test]
    fn a_tampered_boot_reads_what_to_tamper_with() {
        let boot: FirmwareBoot = toml::from_str(
            r#"
name = "tampered"
tier = 2
fixture = "blank-64g"
medium = "usb"
keys = "microsoft_with_mok"
tamper = "boot_image"
"#,
        )
        .unwrap();
        assert_eq!(boot.tamper, Some(Tamper::BootImage));
        boot.validate().unwrap();
        assert!(
            toml::from_str::<FirmwareBoot>(
                r#"
name = "tampered"
tier = 2
fixture = "blank-64g"
medium = "usb"
tamper = "kernel"
"#,
            )
            .is_err()
        );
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
