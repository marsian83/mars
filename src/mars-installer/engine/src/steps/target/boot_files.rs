use super::entries::Access;
use super::entries::TargetEntry;
use super::layout::EspPlace;
use super::layout::InstalledDisk;
use super::system_files;

pub const UKI_ON_ESP: &str = "/EFI/mars/mars.efi";
pub const UKI: &str = "/efi/EFI/mars/mars.efi";
pub const LOADER_ON_ESP: &str = "/efi/EFI/systemd/systemd-bootx64.efi";
pub const FALLBACK_LOADER_ON_ESP: &str = "/efi/EFI/BOOT/BOOTX64.EFI";
pub const LOADER_CONF: &str = "/efi/loader/loader.conf";
pub const MAIN_ENTRY: &str = "/efi/loader/entries/mars.conf";
pub const MAIN_ENTRY_ID: &str = "mars.conf";
const MAIN_ENTRY_ON_PARTITION: &str = "/loader/entries/mars.conf";
const ENTRIES_ON_PARTITION: &str = "/loader/entries";
const UKI_FOLDER_ON_PARTITION: &str = "/EFI/mars";
pub const INSTALLER_LAYOUT_MARKER: &str = "/var/lib/mars-boot/installer-layout";
const AUTO_LISTED_ON_PARTITION: &str = "/EFI/Linux";
pub const SYSTEMD_BOOT: &str = "/usr/lib/systemd/boot/efi/systemd-bootx64.efi";
pub const SYSTEMD_BOOT_SIGNED: &str = "/usr/lib/systemd/boot/efi/systemd-bootx64.efi.signed";
pub const KERNEL_CMDLINE: &str = "/etc/kernel/cmdline";
pub const CRYPTTAB_INITRAMFS: &str = "/etc/crypttab.initramfs";
pub const MKINITCPIO_DROP_IN: &str = "/etc/mkinitcpio.conf.d/10-mars-install.conf";
pub const SBCTL_CONF: &str = "/etc/sbctl/sbctl.conf";
pub const PLYMOUTHD_CONF: &str = "/etc/plymouth/plymouthd.conf";
const SPLASH_SECTION: &str = "Daemon";
const SPLASH_THEME: &str = "mars";
const SHARP_SPLASH_LINE: &str = "DeviceScale=1\n";
const MKINITCPIO_DROP_INS: &str = "/etc/mkinitcpio.conf.d";
const MKINITCPIO_PRESETS: &str = "/etc/mkinitcpio.d";
pub const MODULES: &str = "/usr/lib/modules";
const HOOKS_BEFORE_UNLOCK: [&str; 10] = [
    "base",
    "systemd",
    "plymouth",
    "autodetect",
    "microcode",
    "modconf",
    "kms",
    "keyboard",
    "sd-vconsole",
    "block",
];
const UNLOCK_HOOKS: [&str; 2] = ["sd-encrypt", "mars-undo"];
const HOOKS_AFTER_UNLOCK: [&str; 2] = ["filesystems", "fsck"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kernel {
    pub version: String,
    pub package: String,
}

impl Kernel {
    #[must_use]
    pub fn image_in_modules(&self) -> String {
        format!("{MODULES}/{}/vmlinuz", self.version)
    }

    #[must_use]
    pub fn image_in_boot(&self) -> String {
        format!("/boot/vmlinuz-{}", self.package)
    }

    #[must_use]
    pub fn copy_to_boot(&self, image: Vec<u8>, esp: &EspPlace) -> TargetEntry {
        match esp {
            EspPlace::Ours => system_files::shared_bytes(&self.image_in_boot(), image),
            EspPlace::Windows { .. } => TargetEntry::File {
                path: self.image_in_boot(),
                contents: image,
                access: Access::FatVolume,
            },
        }
    }

    #[must_use]
    pub fn preset_path(&self) -> String {
        format!("{MKINITCPIO_PRESETS}/{}.preset", self.package)
    }

    #[must_use]
    pub fn preset(&self, esp: &EspPlace) -> TargetEntry {
        system_files::shared_file(
            &self.preset_path(),
            format!(
                "ALL_kver=\"{}\"\nPRESETS=('default')\n{}\n",
                self.image_in_boot(),
                uki_line(esp)
            ),
        )
    }
}

#[must_use]
pub fn uki_line(esp: &EspPlace) -> String {
    format!("default_uki=\"{}\"", uki(esp))
}

#[must_use]
pub fn uki(esp: &EspPlace) -> String {
    format!("{}{UKI_ON_ESP}", esp.boot_mount_point())
}

#[must_use]
pub fn main_entry_path(esp: &EspPlace) -> String {
    format!("{}{MAIN_ENTRY_ON_PARTITION}", esp.boot_mount_point())
}

#[must_use]
pub fn entries_folder(esp: &EspPlace) -> String {
    format!("{}{ENTRIES_ON_PARTITION}", esp.boot_mount_point())
}

#[must_use]
pub fn auto_listed_images(esp: &EspPlace) -> String {
    format!("{}{AUTO_LISTED_ON_PARTITION}", esp.boot_mount_point())
}

#[must_use]
pub fn boot_folder(esp: &EspPlace) -> TargetEntry {
    match esp {
        EspPlace::Ours => system_files::shared_folder("/boot"),
        EspPlace::Windows { .. } => TargetEntry::Directory {
            path: "/boot".to_owned(),
            access: Access::FatVolume,
        },
    }
}

#[must_use]
pub fn mkinitcpio_hooks(disk: &InstalledDisk) -> String {
    let mut hooks: Vec<&str> = HOOKS_BEFORE_UNLOCK.to_vec();
    if disk.encrypts() {
        hooks.extend(UNLOCK_HOOKS);
    }
    hooks.extend(HOOKS_AFTER_UNLOCK);
    format!("HOOKS=({})\n", hooks.join(" "))
}

#[must_use]
pub fn loader_conf(esp: &EspPlace) -> &'static str {
    match esp {
        EspPlace::Ours => "timeout 0\neditor no\n",
        EspPlace::Windows { .. } => "timeout 3\neditor no\n",
    }
}

#[must_use]
pub fn main_entry() -> String {
    format!("title Mars\nsort-key mars-1\nuki {UKI_ON_ESP}\n")
}

#[must_use]
pub fn image_config(disk: &InstalledDisk, kernel: &Kernel) -> Vec<TargetEntry> {
    let mut entries = vec![
        system_files::shared_folder("/etc/kernel"),
        system_files::shared_file(KERNEL_CMDLINE, format!("{}\n", disk.kernel_cmdline())),
        TargetEntry::Absent {
            path: CRYPTTAB_INITRAMFS.to_owned(),
        },
        system_files::shared_folder(MKINITCPIO_DROP_INS),
        system_files::shared_file(MKINITCPIO_DROP_IN, mkinitcpio_hooks(disk)),
        system_files::shared_folder(MKINITCPIO_PRESETS),
        kernel.preset(&disk.esp),
        system_files::shared_file(INSTALLER_LAYOUT_MARKER, String::new()),
    ];
    let boot_mount = disk.esp.boot_mount_point();
    let folders = [UKI_FOLDER_ON_PARTITION, ENTRIES_ON_PARTITION];
    entries.extend(folders.map(|folder| TargetEntry::Directory {
        path: format!("{boot_mount}{folder}"),
        access: Access::FatVolume,
    }));
    entries
}

#[must_use]
pub fn loader_entries(esp: &EspPlace, main_entry_file: String) -> Vec<TargetEntry> {
    let main = TargetEntry::File {
        path: main_entry_file,
        contents: main_entry().into_bytes(),
        access: Access::FatVolume,
    };
    match esp {
        EspPlace::Ours => vec![
            TargetEntry::File {
                path: LOADER_CONF.to_owned(),
                contents: loader_conf(esp).as_bytes().to_vec(),
                access: Access::FatVolume,
            },
            main,
        ],
        EspPlace::Windows { .. } => vec![main],
    }
}

#[must_use]
pub fn with_sharp_splash(plymouthd_conf: &str) -> Option<String> {
    let mut written = String::with_capacity(plymouthd_conf.len() + SHARP_SPLASH_LINE.len());
    let mut section = "";
    let mut themed = false;
    let mut sharp = false;
    for line in plymouthd_conf.lines() {
        let trimmed = line.trim();
        if let Some(name) = trimmed
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            if section == SPLASH_SECTION && !sharp {
                written.push_str(SHARP_SPLASH_LINE);
                sharp = true;
            }
            section = name;
        } else if section == SPLASH_SECTION
            && let Some((key, value)) = trimmed.split_once('=')
        {
            match key.trim() {
                "DeviceScale" => continue,
                "Theme" => themed = value.trim() == SPLASH_THEME,
                _ => {}
            }
        }
        written.push_str(line);
        written.push('\n');
    }
    if section == SPLASH_SECTION && !sharp {
        written.push_str(SHARP_SPLASH_LINE);
        sharp = true;
    }
    (themed && sharp).then_some(written)
}

#[must_use]
pub fn splash_is_sharp(plymouthd_conf: &str) -> bool {
    with_sharp_splash(plymouthd_conf).as_deref() == Some(plymouthd_conf)
}

#[must_use]
pub fn sbctl_home_is_boot_state(sbctl_conf: &str, boot_state: &str) -> Option<String> {
    let mut keydir = None;
    for line in sbctl_conf.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        let kept_in_boot_state = value
            .strip_prefix(boot_state)
            .is_some_and(|rest| rest.starts_with('/') && !rest.contains(".."));
        match key.trim() {
            "keydir" if kept_in_boot_state => keydir = Some(value.to_owned()),
            "keydir" | "guid" | "files_db" | "bundles_db" if !kept_in_boot_state => return None,
            _ => {}
        }
    }
    keydir
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARS_SBCTL_CONF: &str = "landlock: true\nkeydir: /var/lib/mars-boot/sbctl/keys\nguid: /var/lib/mars-boot/sbctl/GUID\nfiles_db: /var/lib/mars-boot/sbctl/files.json\nbundles_db: /var/lib/mars-boot/sbctl/bundles.json\n";

    #[test]
    fn keys_live_in_boot_state() {
        assert_eq!(
            sbctl_home_is_boot_state(MARS_SBCTL_CONF, "/var/lib/mars-boot").as_deref(),
            Some("/var/lib/mars-boot/sbctl/keys")
        );
    }

    #[test]
    fn keys_anywhere_else_are_refused() {
        let in_root = "keydir: /var/lib/sbctl/keys\n";
        assert_eq!(
            sbctl_home_is_boot_state(in_root, "/var/lib/mars-boot"),
            None
        );
        let files_elsewhere =
            MARS_SBCTL_CONF.replace("files_db: /var/lib/mars-boot", "files_db: /var/lib");
        assert_eq!(
            sbctl_home_is_boot_state(&files_elsewhere, "/var/lib/mars-boot"),
            None
        );
        assert_eq!(
            sbctl_home_is_boot_state("landlock: true\n", "/var/lib/mars-boot"),
            None
        );
        let escaping = "keydir: /var/lib/mars-boot/../sbctl/keys\n";
        assert_eq!(
            sbctl_home_is_boot_state(escaping, "/var/lib/mars-boot"),
            None
        );
    }

    #[test]
    fn the_splash_gets_real_pixels_and_keeps_the_rest() {
        let image = "[Daemon]\nTheme=mars\nShowDelay=0\n";
        let sharp = with_sharp_splash(image).unwrap();
        assert_eq!(sharp, "[Daemon]\nTheme=mars\nShowDelay=0\nDeviceScale=1\n");
        assert!(splash_is_sharp(&sharp));
        assert!(!splash_is_sharp(image));
        assert_eq!(with_sharp_splash(&sharp).unwrap(), sharp);
        let scaled_twice = "[Daemon]\nDeviceScale=2\nTheme = mars\n[Other]\nDeviceScale=3\n";
        assert_eq!(
            with_sharp_splash(scaled_twice).unwrap(),
            "[Daemon]\nTheme = mars\nDeviceScale=1\n[Other]\nDeviceScale=3\n"
        );
    }

    #[test]
    fn a_splash_without_the_mars_theme_is_refused() {
        assert_eq!(with_sharp_splash("[Daemon]\nTheme=spinner\n"), None);
        assert_eq!(with_sharp_splash("[Other]\nTheme=mars\n"), None);
        assert_eq!(with_sharp_splash(""), None);
    }

    #[test]
    fn beside_windows_the_boot_image_and_entry_live_on_our_xbootldr() {
        let shared = EspPlace::Windows {
            partuuid: "b1b1b1b1-0000-4000-8000-000000000003".to_owned(),
        };
        assert_eq!(uki(&EspPlace::Ours), UKI);
        assert_eq!(main_entry_path(&EspPlace::Ours), MAIN_ENTRY);
        assert_eq!(uki(&shared), "/boot/EFI/mars/mars.efi");
        assert_eq!(main_entry_path(&shared), "/boot/loader/entries/mars.conf");
        let placed: Vec<String> = loader_entries(&shared, main_entry_path(&shared))
            .iter()
            .map(|entry| entry.path().to_owned())
            .collect();
        assert_eq!(placed, ["/boot/loader/entries/mars.conf"]);
        assert_ne!(loader_conf(&shared), loader_conf(&EspPlace::Ours));
    }

    const MARS_UNDO: &str = include_str!("../../../../../mars-undo/mars-undo");

    #[test]
    fn the_main_entry_is_what_mars_undo_writes_again() {
        let printed = MARS_UNDO
            .lines()
            .find_map(|line| line.strip_prefix("main_entry_text() { printf '"))
            .and_then(|rest| rest.split_once('\'').map(|(format, _)| format))
            .expect("mars-undo prints its main entry with printf");
        assert_eq!(main_entry(), printed.replace("\\n", "\n"));
    }
}
