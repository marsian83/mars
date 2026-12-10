const UNHELD: &[char] = &['"', '*', ':', '<', '>', '?', '\\', '|'];
const STRIPPED_AT_END: &[char] = &['.', ' '];
const DEVICES: [&str; 6] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];
const NUMBERED_DEVICES: [&str; 2] = ["COM", "LPT"];
const DEVICE_NUMBERS: [char; 12] = ['1', '2', '3', '4', '5', '6', '7', '8', '9', '¹', '²', '³'];
const BASE_ENDS_AT: [char; 2] = ['.', ':'];

#[must_use]
pub fn unheld(letter: char) -> bool {
    letter < ' ' || UNHELD.contains(&letter)
}

#[must_use]
pub fn holds(name: &str) -> bool {
    !name.contains(unheld) && !name.ends_with(STRIPPED_AT_END)
}

#[must_use]
pub fn without_stripped_end(name: &str) -> &str {
    name.trim_end_matches(STRIPPED_AT_END)
}

#[must_use]
pub fn is_device_name(name: &str) -> bool {
    let base = name
        .split(BASE_ENDS_AT)
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ');
    DEVICES
        .iter()
        .any(|device| base.eq_ignore_ascii_case(device))
        || is_numbered_device(base)
}

fn is_numbered_device(base: &str) -> bool {
    let mut letters = base.chars();
    let prefix: String = letters.by_ref().take(3).collect();
    let (Some(number), None) = (letters.next(), letters.next()) else {
        return false;
    };
    DEVICE_NUMBERS.contains(&number)
        && NUMBERED_DEVICES
            .iter()
            .any(|device| prefix.eq_ignore_ascii_case(device))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_names_are_found_with_any_case_extension_or_trailing_space() {
        for name in [
            "CON",
            "con",
            "Nul",
            "aux.txt",
            "NUL.tar.gz",
            "prn ",
            "PRN .txt",
            "COM1",
            "lpt9.log",
            "COM¹",
            "lpt³",
            "CONIN$",
            "conout$.txt",
            "AUX:stream",
        ] {
            assert!(is_device_name(name), "{name}");
        }
    }

    #[test]
    fn names_that_only_look_like_devices_are_not() {
        for name in [
            "CONSOLE", "icon", "NULL.txt", "COM", "COM0", "COM10", "LPT⁴", "my CON", ".CON",
            "CON1", "CONIN", "",
        ] {
            assert!(!is_device_name(name), "{name}");
        }
    }

    #[test]
    fn windows_drives_hold_names_without_its_reserved_marks() {
        assert!(holds("Report 2024.pdf"));
        assert!(holds(".hidden"));
        assert!(!holds("a:b.txt"));
        assert!(!holds("tab\there"));
        assert!(!holds("ends with dot."));
        assert!(!holds("ends with space "));
        assert_eq!(without_stripped_end("spaces . "), "spaces");
    }
}
