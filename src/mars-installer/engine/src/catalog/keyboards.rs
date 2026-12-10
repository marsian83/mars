use std::path::Path;

use mars_install_proto::CatalogKeyboard;

use crate::answers::keymap_exists;

const LAYOUT_SECTION: &str = "! layout";
const VARIANT_SECTION: &str = "! variant";
const SECTION_MARK: &str = "!";
const NO_VARIANT: &str = "-";
const PLAIN_KEYMAP: &str = "us";

struct XkbEntry<'rules> {
    layout: &'rules str,
    variant: &'rules str,
    name: &'rules str,
}

struct ConsolePairing<'map> {
    keymap: &'map str,
    layout: &'map str,
    variant: &'map str,
}

#[must_use]
pub(super) fn keyboards(
    xkb_rules: &str,
    model_map: &str,
    keymaps_dir: &Path,
) -> Vec<CatalogKeyboard> {
    let pairings = console_pairings(model_map);
    let keymap_for = |entry: &XkbEntry<'_>| {
        let exact = pairings
            .iter()
            .find(|pairing| pairing.layout == entry.layout && pairing.variant == entry.variant);
        let layout_only = pairings
            .iter()
            .find(|pairing| pairing.layout == entry.layout && pairing.variant.is_empty());
        [
            exact.map(|pairing| pairing.keymap),
            layout_only.map(|pairing| pairing.keymap),
        ]
        .into_iter()
        .flatten()
        .chain([entry.layout])
        .find(|keymap| keymap_exists(keymaps_dir, keymap))
        .unwrap_or(PLAIN_KEYMAP)
        .to_owned()
    };
    xkb_entries(xkb_rules)
        .into_iter()
        .map(|entry| CatalogKeyboard {
            console_keymap: keymap_for(&entry),
            layout: entry.layout.to_owned(),
            variant: entry.variant.to_owned(),
            name: entry.name.to_owned(),
        })
        .collect()
}

fn xkb_entries(xkb_rules: &str) -> Vec<XkbEntry<'_>> {
    let layouts = section(xkb_rules, LAYOUT_SECTION);
    let variants = section(xkb_rules, VARIANT_SECTION);
    let mut entries = Vec::new();
    for (layout, name) in &layouts {
        entries.push(XkbEntry {
            layout,
            variant: "",
            name,
        });
        let of_layout = variants.iter().filter_map(|(variant, described)| {
            let name = described.strip_prefix(layout)?.strip_prefix(": ")?;
            Some(XkbEntry {
                layout,
                variant,
                name,
            })
        });
        entries.extend(of_layout);
    }
    entries
}

fn section<'rules>(xkb_rules: &'rules str, heading: &str) -> Vec<(&'rules str, &'rules str)> {
    xkb_rules
        .lines()
        .skip_while(|line| line.trim_end() != heading)
        .skip(1)
        .take_while(|line| !line.starts_with(SECTION_MARK))
        .filter_map(|line| {
            let (word, rest) = line.trim().split_once(char::is_whitespace)?;
            Some((word, rest.trim()))
        })
        .collect()
}

fn console_pairings(model_map: &str) -> Vec<ConsolePairing<'_>> {
    model_map
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let mut columns = line.split_whitespace();
            let keymap = columns.next()?;
            let layout = columns.next()?;
            let variant = columns.nth(1)?;
            let single = !layout.contains(',') && !variant.contains(',');
            single.then_some(ConsolePairing {
                keymap,
                layout,
                variant: if variant == NO_VARIANT { "" } else { variant },
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    const XKB_RULES: &str = "\
! model
  pc105           Generic 105-key PC

! layout
  us              English (US)
  de              German
  ara             Arabic

! variant
  intl            us: English (US, intl., with dead keys)
  nodeadkeys      de: German (no dead keys)
  azerty          ara: Arabic (AZERTY)

! option
  grp             Switching to another layout
";

    const MODEL_MAP: &str = "\
# consolelayout\txlayout\txmodel\txvariant\txoptions
us\t\t\tus\tpc105\t\t-\tterminate:ctrl_alt_bksp
us-acentos\t\tus\tpc105\t\tintl\tterminate:ctrl_alt_bksp
de\t\t\tde\tpc105\t\t-\tterminate:ctrl_alt_bksp
de-latin1-nodeadkeys\tde\tpc105\t\tnodeadkeys\tterminate:ctrl_alt_bksp
ruwin_alt-UTF-8\tus,ru\tpc105\t\t,winkeys\tterminate:ctrl_alt_bksp
";

    fn keymaps() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for file in [
            "i386/qwerty/us.map.gz",
            "i386/qwerty/us-acentos.map.gz",
            "i386/qwertz/de.map.gz",
        ] {
            let path = dir.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"").unwrap();
        }
        dir
    }

    fn listed(keyboards: &[CatalogKeyboard]) -> Vec<(&str, &str, &str, &str)> {
        keyboards
            .iter()
            .map(|keyboard| {
                (
                    keyboard.layout.as_str(),
                    keyboard.variant.as_str(),
                    keyboard.name.as_str(),
                    keyboard.console_keymap.as_str(),
                )
            })
            .collect()
    }

    #[test]
    fn each_layout_comes_with_its_variants_and_a_console_keymap_that_exists() {
        let dir = keymaps();
        let keyboards = keyboards(XKB_RULES, MODEL_MAP, dir.path());
        assert_eq!(
            listed(&keyboards),
            [
                ("us", "", "English (US)", "us"),
                (
                    "us",
                    "intl",
                    "English (US, intl., with dead keys)",
                    "us-acentos"
                ),
                ("de", "", "German", "de"),
                ("de", "nodeadkeys", "German (no dead keys)", "de"),
                ("ara", "", "Arabic", "us"),
                ("ara", "azerty", "Arabic (AZERTY)", "us"),
            ]
        );
    }
}
