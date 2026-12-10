use mars_install_proto::CatalogKeyboard;

const PAIRLESS_KEYMAP: &str = "us";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Keyboard {
    pub(crate) id: String,
    pub(crate) layout: String,
    pub(crate) variant: String,
    pub(crate) keymap: String,
    pub(crate) starts_as_us: bool,
    pub(crate) name: String,
    pub(crate) short: String,
}

impl From<CatalogKeyboard> for Keyboard {
    fn from(entry: CatalogKeyboard) -> Self {
        let id = if entry.variant.is_empty() {
            entry.layout.clone()
        } else {
            format!("{}+{}", entry.layout, entry.variant)
        };
        let starts_as_us = entry.console_keymap.is_empty()
            || (entry.console_keymap == PAIRLESS_KEYMAP && entry.layout != PAIRLESS_KEYMAP);
        let keymap = if entry.console_keymap.is_empty() {
            PAIRLESS_KEYMAP.to_owned()
        } else {
            entry.console_keymap
        };
        Self {
            id,
            short: entry.layout.to_uppercase(),
            starts_as_us,
            keymap,
            layout: entry.layout,
            variant: entry.variant,
            name: entry.name,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_variant_joins_its_layout_in_the_id_and_a_us_console_keymap_starts_as_us() {
        let keyboard = Keyboard::from(CatalogKeyboard {
            layout: "de".to_owned(),
            variant: "nodeadkeys".to_owned(),
            name: "German (no dead keys)".to_owned(),
            console_keymap: "us".to_owned(),
        });
        assert_eq!(keyboard.id, "de+nodeadkeys");
        assert_eq!(keyboard.short, "DE");
        assert_eq!(keyboard.keymap, "us");
        assert!(keyboard.starts_as_us);
    }
}
