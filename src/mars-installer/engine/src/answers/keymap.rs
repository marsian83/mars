use std::fs;
use std::path::Path;

const KEYMAP_SUFFIXES: [&str; 4] = [".map.gz", ".map", ".map.zst", ".map.bz2"];
const MAX_NAME_BYTES: usize = 64;
const MAX_KEYMAP_DEPTH: usize = 4;

#[must_use]
pub(super) fn is_layout_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= MAX_NAME_BYTES && name.bytes().all(is_layout_byte)
}

#[must_use]
pub(super) fn is_variant_name(name: &str) -> bool {
    name.len() <= MAX_NAME_BYTES && name.bytes().all(is_layout_byte)
}

fn is_layout_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')
}

#[must_use]
pub(super) fn keymap_exists(keymaps_dir: &Path, keymap: &str) -> bool {
    let well_formed = !keymap.is_empty()
        && keymap.len() <= MAX_NAME_BYTES
        && !keymap.starts_with('.')
        && keymap
            .bytes()
            .all(|byte| is_layout_byte(byte) || byte == b'.');
    well_formed && found_below(keymaps_dir, keymap, MAX_KEYMAP_DEPTH)
}

fn found_below(dir: &Path, keymap: &str, depth_left: usize) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name();
        if kind.is_file() && is_keymap_file(&name.to_string_lossy(), keymap) {
            return true;
        }
        if kind.is_dir() && depth_left > 0 && found_below(&entry.path(), keymap, depth_left - 1) {
            return true;
        }
    }
    false
}

fn is_keymap_file(file_name: &str, keymap: &str) -> bool {
    KEYMAP_SUFFIXES
        .iter()
        .any(|suffix| file_name.strip_suffix(suffix) == Some(keymap))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keymaps() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for file in [
            "i386/qwerty/us.map.gz",
            "i386/qwertz/de-latin1-nodeadkeys.map.gz",
            "i386/include/qwerty-layout.inc",
        ] {
            let path = dir.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"").unwrap();
        }
        dir
    }

    #[test]
    fn a_keymap_exists_when_kbd_ships_its_map_file() {
        let dir = keymaps();
        assert!(keymap_exists(dir.path(), "us"));
        assert!(keymap_exists(dir.path(), "de-latin1-nodeadkeys"));
    }

    #[test]
    fn anything_else_is_not_a_keymap() {
        let dir = keymaps();
        for keymap in [
            "",
            "fr",
            "qwerty-layout",
            "../us",
            "i386/qwerty/us",
            ".map",
            "us.map",
        ] {
            assert!(!keymap_exists(dir.path(), keymap), "{keymap}");
        }
    }

    #[test]
    fn layout_and_variant_names_are_xkb_words() {
        assert!(is_layout_name("de") && is_variant_name("nodeadkeys") && is_variant_name(""));
        assert!(!is_layout_name("") && !is_layout_name("us;rm") && !is_variant_name("a b"));
    }
}
