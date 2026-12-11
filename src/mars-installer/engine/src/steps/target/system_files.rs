use super::entries::Access;
use super::entries::Owner;
use super::entries::TargetEntry;

const LONGEST_HOSTNAME: usize = 63;
const SHARED_MODE: u32 = 0o644;
const SHARED_FOLDER_MODE: u32 = 0o755;
const MACHINE_ID_MODE: u32 = 0o444;
const SECRET_MODE: u32 = 0o600;
const SECRET_FOLDER_MODE: u32 = 0o700;
const ZONEINFO: &str = "/usr/share/zoneinfo";
const IWD_STATE: &str = "/var/lib/iwd";
const IWD_KINDS: [&str; 2] = ["psk", "open"];
const SESSION_UNIT: &str = "/usr/lib/systemd/system/mars-session@.service";
const SESSION_WANTS: &str = "/etc/systemd/system/graphical.target.wants";
const MARS_STATE: &str = "/var/lib/mars";
const SESSION_AT_BOOT_MARK: &str = "/var/lib/mars/session-at-boot";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HardwareClock {
    Utc,
    Local,
}

#[must_use]
pub fn shared_file(path: &str, contents: String) -> TargetEntry {
    shared_bytes(path, contents.into_bytes())
}

#[must_use]
pub fn shared_bytes(path: &str, contents: Vec<u8>) -> TargetEntry {
    TargetEntry::File {
        path: path.to_owned(),
        contents,
        access: Access::Exact {
            mode: SHARED_MODE,
            owner: Owner::ROOT,
        },
    }
}

#[must_use]
pub fn shared_folder(path: &str) -> TargetEntry {
    TargetEntry::Directory {
        path: path.to_owned(),
        access: Access::Exact {
            mode: SHARED_FOLDER_MODE,
            owner: Owner::ROOT,
        },
    }
}

#[must_use]
pub fn secret_file(path: &str, contents: Vec<u8>) -> TargetEntry {
    TargetEntry::File {
        path: path.to_owned(),
        contents,
        access: Access::Exact {
            mode: SECRET_MODE,
            owner: Owner::ROOT,
        },
    }
}

#[must_use]
pub fn machine_id(id: [u8; 16]) -> TargetEntry {
    TargetEntry::File {
        path: "/etc/machine-id".to_owned(),
        contents: format!("{}\n", crate::units::hex(&id)).into_bytes(),
        access: Access::Exact {
            mode: MACHINE_ID_MODE,
            owner: Owner::ROOT,
        },
    }
}

#[must_use]
pub fn is_hostname(name: &str) -> bool {
    (1..=LONGEST_HOSTNAME).contains(&name.len())
        && !name.starts_with('-')
        && !name.ends_with('-')
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '-')
}

#[must_use]
pub fn is_locale(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_.@-".contains(character))
}

#[must_use]
pub fn zone_path(zone: &str) -> Option<String> {
    let plain = !zone.is_empty()
        && zone.split('/').all(|part| {
            !part.is_empty()
                && !part.starts_with('.')
                && part
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || "_+-".contains(character))
        });
    plain.then(|| format!("{ZONEINFO}/{zone}"))
}

#[must_use]
pub fn session_at_boot(username: &str) -> Vec<TargetEntry> {
    vec![
        shared_folder(SESSION_WANTS),
        TargetEntry::Link {
            path: format!("{SESSION_WANTS}/mars-session@{username}.service"),
            points_to: SESSION_UNIT.to_owned(),
        },
        shared_folder(MARS_STATE),
        shared_file(SESSION_AT_BOOT_MARK, String::new()),
    ]
}

#[must_use]
pub fn localtime_link(zone: &str) -> TargetEntry {
    TargetEntry::Link {
        path: "/etc/localtime".to_owned(),
        points_to: format!("..{ZONEINFO}/{zone}"),
    }
}

#[must_use]
pub fn adjtime(clock: HardwareClock) -> TargetEntry {
    let kind = match clock {
        HardwareClock::Utc => "UTC",
        HardwareClock::Local => "LOCAL",
    };
    shared_file("/etc/adjtime", format!("0.0 0 0.0\n0\n{kind}\n"))
}

#[must_use]
pub fn with_locale_enabled(locale_gen: &str, locale: &str) -> Option<String> {
    let mut found = false;
    let mut enabled = String::with_capacity(locale_gen.len());
    for line in locale_gen.lines() {
        let uncommented = line.strip_prefix('#').unwrap_or(line);
        let names_locale = uncommented.split_whitespace().next() == Some(locale)
            && uncommented.split_whitespace().count() == 2;
        if names_locale {
            found = true;
            enabled.push_str(uncommented);
        } else {
            enabled.push_str(line);
        }
        enabled.push('\n');
    }
    found.then_some(enabled)
}

#[must_use]
pub fn iwd_profile_name(file_name: &str) -> Option<&str> {
    let (network, kind) = file_name.rsplit_once('.')?;
    let hex_named = network
        .strip_prefix('=')
        .is_some_and(|hex| !hex.is_empty() && hex.chars().all(|digit| digit.is_ascii_hexdigit()));
    let plainly_named = !network.is_empty()
        && network
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || " _-".contains(character));
    (IWD_KINDS.contains(&kind) && (hex_named || plainly_named)).then_some(file_name)
}

#[must_use]
pub fn iwd_profile(file_name: &str, contents: Vec<u8>) -> [TargetEntry; 2] {
    [
        TargetEntry::Directory {
            path: IWD_STATE.to_owned(),
            access: Access::Exact {
                mode: SECRET_FOLDER_MODE,
                owner: Owner::ROOT,
            },
        },
        secret_file(&format!("{IWD_STATE}/{file_name}"), contents),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enables_only_the_chosen_locale() {
        let image = "# comment\n#en_GB.UTF-8 UTF-8\n#en_GB ISO-8859-1\n#en_US.UTF-8 UTF-8\n";
        assert_eq!(
            with_locale_enabled(image, "en_GB.UTF-8").unwrap(),
            "# comment\nen_GB.UTF-8 UTF-8\n#en_GB ISO-8859-1\n#en_US.UTF-8 UTF-8\n"
        );
        assert_eq!(with_locale_enabled(image, "xx_XX.UTF-8"), None);
        let again = with_locale_enabled(image, "en_GB.UTF-8").unwrap();
        assert_eq!(with_locale_enabled(&again, "en_GB.UTF-8").unwrap(), again);
    }

    #[test]
    fn zones_stay_inside_zoneinfo() {
        assert_eq!(
            zone_path("America/Argentina/Buenos_Aires").unwrap(),
            "/usr/share/zoneinfo/America/Argentina/Buenos_Aires"
        );
        for bad in [
            "",
            "../../etc/shadow",
            "Europe//Paris",
            "/Europe/Paris",
            "Etc/..",
        ] {
            assert_eq!(zone_path(bad), None, "{bad}");
        }
    }

    #[test]
    fn hostnames_are_one_label() {
        assert!(is_hostname("mars-laptop"));
        for bad in [
            "",
            "-mars",
            "mars-",
            "mars.local",
            "mars laptop",
            &"a".repeat(64),
        ] {
            assert!(!is_hostname(bad), "{bad}");
        }
    }

    #[test]
    fn iwd_profiles_are_named_as_iwd_names_them() {
        assert!(iwd_profile_name("Home Wifi.psk").is_some());
        assert!(iwd_profile_name("=e298a5.psk").is_some());
        assert!(iwd_profile_name("Office.8021x").is_none());
        assert!(iwd_profile_name("../shadow.psk").is_none());
        assert!(iwd_profile_name("=.psk").is_none());
    }
}
