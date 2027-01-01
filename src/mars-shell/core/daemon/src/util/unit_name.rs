const APP_PREFIX: &str = "app-";
const FLATPAK_LAUNCHER: &str = "flatpak";
const WORK_SCOPE: &str = "-work-";
const UNIT_SUFFIXES: [&str; 3] = [".scope", ".service", ".slice"];
const SHORTEST_RANDOM_SUFFIX: usize = 4;
const ESCAPE: u8 = b'\\';
const BYTE_IN_HEX: u8 = b'x';
const ESCAPED_LENGTH: usize = "x2d".len();
const HEX: u32 = 16;

pub struct Unescaped {
    bytes: Vec<u8>,
    every_escape_was_read: bool,
}

impl Unescaped {
    #[must_use]
    pub fn read(name: &str) -> Unescaped {
        let mut bytes = Vec::with_capacity(name.len());
        let mut every_escape_was_read = true;
        let mut rest = name.as_bytes();
        while let Some((&first, after)) = rest.split_first() {
            let escaped = if first == ESCAPE {
                escaped_byte(after)
            } else {
                None
            };
            if let Some(byte) = escaped {
                bytes.push(byte);
                rest = &after[ESCAPED_LENGTH..];
            } else {
                every_escape_was_read &= first != ESCAPE;
                bytes.push(first);
                rest = after;
            }
        }
        Unescaped {
            bytes,
            every_escape_was_read,
        }
    }

    #[must_use]
    pub fn strict(self) -> Option<String> {
        if self.every_escape_was_read {
            String::from_utf8(self.bytes).ok()
        } else {
            None
        }
    }

    #[must_use]
    pub fn lossy(&self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }
}

fn escaped_byte(after_escape: &[u8]) -> Option<u8> {
    let [BYTE_IN_HEX, high, low, ..] = after_escape else {
        return None;
    };
    let digit = |byte: u8| char::from(byte).to_digit(HEX);
    u8::try_from(digit(*high)? * HEX + digit(*low)?).ok()
}

#[must_use]
pub fn without_suffix(unit: &str) -> &str {
    UNIT_SUFFIXES
        .iter()
        .find_map(|suffix| unit.strip_suffix(suffix))
        .unwrap_or(unit)
}

#[must_use]
pub fn plain_name(unit: &str) -> String {
    Unescaped::read(without_suffix(unit)).lossy()
}

#[must_use]
pub fn app_identifier(unit: &str, desktops: &[String]) -> Option<String> {
    let name = plain_name(unit);
    let name = name.strip_prefix(APP_PREFIX)?;
    let name = name.split_once(WORK_SCOPE).map_or(name, |(app, _)| app);
    let name = desktops
        .iter()
        .map(String::as_str)
        .chain([FLATPAK_LAUNCHER])
        .find_map(|launcher| name.strip_prefix(launcher)?.strip_prefix('-'))
        .unwrap_or(name);
    Some(name.to_string())
}

#[must_use]
pub fn without_random_suffix(identifier: &str) -> &str {
    match identifier.rsplit_once('-') {
        Some((name, last)) if looks_random(last) => name,
        _ => identifier,
    }
}

fn looks_random(part: &str) -> bool {
    part.len() >= SHORTEST_RANDOM_SUFFIX && part.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[must_use]
pub fn shorter_guesses(identifier: &str) -> Vec<&str> {
    let mut guesses = vec![identifier];
    let mut rest = identifier;
    while let Some((shorter, _)) = rest.rsplit_once('-') {
        guesses.push(shorter);
        rest = shorter;
    }
    guesses
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desktops() -> Vec<String> {
        vec!["Hyprland".to_string()]
    }

    #[test]
    fn an_app_scope_names_its_app_without_desktop_random_or_work_parts() {
        let zen = app_identifier("app-Hyprland-zen\\x2dbrowser-81da4feb.scope", &desktops());
        assert_eq!(zen.as_deref(), Some("zen-browser-81da4feb"));
        assert_eq!(without_random_suffix("zen-browser-81da4feb"), "zen-browser");
        let work = app_identifier(
            "app-com.microsoft.VSCode-2498-work-2812-work-5224.scope",
            &desktops(),
        );
        assert_eq!(work.as_deref(), Some("com.microsoft.VSCode-2498"));
        assert_eq!(
            without_random_suffix("com.microsoft.VSCode-2498"),
            "com.microsoft.VSCode"
        );
        assert_eq!(
            without_random_suffix("ghostty-transient"),
            "ghostty-transient"
        );
        assert_eq!(app_identifier("dconf.service", &desktops()), None);
    }

    #[test]
    fn a_flatpak_scope_names_its_app_id_without_the_launcher() {
        let calculator =
            app_identifier("app-flatpak-org.gnome.Calculator-81234.scope", &desktops());
        assert_eq!(calculator.as_deref(), Some("org.gnome.Calculator-81234"));
    }

    #[test]
    fn guesses_drop_one_dashed_part_at_a_time() {
        assert_eq!(
            shorter_guesses("ghostty-transient-1089009"),
            ["ghostty-transient-1089009", "ghostty-transient", "ghostty"]
        );
    }

    #[test]
    fn escapes_decode_and_suffixes_go() {
        assert_eq!(plain_name("app-mars\\x2dinbox.slice"), "app-mars-inbox");
        assert_eq!(
            plain_name("app-Hyprland-Caf\\xc3\\xa9-81da4feb.scope"),
            "app-Hyprland-Café-81da4feb"
        );
        for bad in ["a\\xzz", "a\\x+f", "a\\y2d", "a\\x2", "a\\"] {
            assert_eq!(plain_name(bad), bad);
        }
        assert_eq!(
            plain_name("dbus-:1.2-org.freedesktop.secrets@0.service"),
            "dbus-:1.2-org.freedesktop.secrets@0"
        );
    }
}
