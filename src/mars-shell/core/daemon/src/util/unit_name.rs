const APP_PREFIX: &str = "app-";
const FLATPAK_LAUNCHER: &str = "flatpak";
const WORK_SCOPE: &str = "-work-";
const UNIT_SUFFIXES: [&str; 3] = [".scope", ".service", ".slice"];
const SHORTEST_RANDOM_SUFFIX: usize = 4;
const ESCAPE: &str = "\\x";
const ESCAPED_BYTE_DIGITS: usize = 2;
const HEX: u32 = 16;

#[must_use]
pub fn unescaped(name: &str) -> String {
    let mut plain = String::with_capacity(name.len());
    let mut rest = name;
    while let Some((before, after)) = rest.split_once(ESCAPE) {
        plain.push_str(before);
        let decoded = after
            .get(..ESCAPED_BYTE_DIGITS)
            .and_then(|digits| u32::from_str_radix(digits, HEX).ok())
            .and_then(char::from_u32);
        if let Some(character) = decoded {
            plain.push(character);
            rest = &after[ESCAPED_BYTE_DIGITS..];
        } else {
            plain.push_str(ESCAPE);
            rest = after;
        }
    }
    plain.push_str(rest);
    plain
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
    unescaped(without_suffix(unit))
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
            plain_name("dbus-:1.2-org.freedesktop.secrets@0.service"),
            "dbus-:1.2-org.freedesktop.secrets@0"
        );
    }
}
