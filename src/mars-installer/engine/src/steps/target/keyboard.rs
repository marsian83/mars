use std::fmt::Write;

const HOOK_DEFAULT_KEYMAP: &str = "us";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keyboard {
    pub console_keymap: String,
    pub xkb_layout: String,
    pub xkb_model: String,
    pub xkb_variant: String,
    pub xkb_options: String,
}

impl Keyboard {
    #[must_use]
    pub fn is_well_formed(&self) -> bool {
        let keymap_fits = !self.console_keymap.is_empty()
            && self
                .console_keymap
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "_.-".contains(character));
        keymap_fits
            && !self.xkb_layout.is_empty()
            && [
                &self.xkb_layout,
                &self.xkb_model,
                &self.xkb_variant,
                &self.xkb_options,
            ]
            .iter()
            .all(|field| field.chars().all(is_xkb_character))
    }

    #[must_use]
    pub fn vconsole_conf(&self) -> String {
        let mut conf = format!("KEYMAP={}\n", self.console_keymap);
        for field in self.xkb_fields() {
            writeln!(conf, "{}={}", field.vconsole_key, field.value)
                .expect("writing to a String never fails");
        }
        conf
    }

    #[must_use]
    pub fn xorg_keyboard_conf(&self) -> String {
        let mut conf = String::from(
            "Section \"InputClass\"\n        Identifier \"system-keyboard\"\n        MatchIsKeyboard \"on\"\n",
        );
        for field in self.xkb_fields() {
            writeln!(
                conf,
                "        Option \"{}\" \"{}\"",
                field.xorg_option, field.value
            )
            .expect("writing to a String never fails");
        }
        conf.push_str("EndSection\n");
        conf
    }

    fn xkb_fields(&self) -> impl Iterator<Item = XkbField<'_>> {
        [
            XkbField::new("XKBLAYOUT", "XkbLayout", &self.xkb_layout),
            XkbField::new("XKBMODEL", "XkbModel", &self.xkb_model),
            XkbField::new("XKBVARIANT", "XkbVariant", &self.xkb_variant),
            XkbField::new("XKBOPTIONS", "XkbOptions", &self.xkb_options),
        ]
        .into_iter()
        .filter(|field| !field.value.is_empty())
    }
}

struct XkbField<'keyboard> {
    vconsole_key: &'static str,
    xorg_option: &'static str,
    value: &'keyboard str,
}

impl<'keyboard> XkbField<'keyboard> {
    fn new(vconsole_key: &'static str, xorg_option: &'static str, value: &'keyboard str) -> Self {
        Self {
            vconsole_key,
            xorg_option,
            value,
        }
    }
}

pub(crate) fn console_keymap(vconsole_conf: &str) -> &str {
    vconsole_conf
        .lines()
        .rev()
        .find_map(|line| line.trim().strip_prefix("KEYMAP="))
        .map(|keymap| keymap.trim_matches(['"', '\'']))
        .filter(|keymap| !keymap.is_empty())
        .unwrap_or(HOOK_DEFAULT_KEYMAP)
}

fn is_xkb_character(character: char) -> bool {
    character.is_ascii_alphanumeric() || "_-+,:()".contains(character)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn german() -> Keyboard {
        Keyboard {
            console_keymap: "de-latin1".to_owned(),
            xkb_layout: "de".to_owned(),
            xkb_model: "pc105".to_owned(),
            xkb_variant: String::new(),
            xkb_options: "caps:escape".to_owned(),
        }
    }

    #[test]
    fn empty_fields_are_left_out_as_localectl_does() {
        assert_eq!(
            german().vconsole_conf(),
            "KEYMAP=de-latin1\nXKBLAYOUT=de\nXKBMODEL=pc105\nXKBOPTIONS=caps:escape\n"
        );
    }

    #[test]
    fn the_console_keymap_is_the_one_the_boot_image_gets() {
        assert_eq!(console_keymap(&german().vconsole_conf()), "de-latin1");
        assert_eq!(console_keymap("KEYMAP='de'\n"), "de");
        assert_eq!(console_keymap("KEYMAP=\"de\"\n"), "de");
        assert_eq!(console_keymap("KEYMAP=de\nKEYMAP=fr\n"), "fr");
        for unnamed in ["", "XKBLAYOUT=de\n", "KEYMAP=\n", "#KEYMAP=de\n"] {
            assert_eq!(console_keymap(unnamed), "us", "{unnamed:?}");
        }
    }

    #[test]
    fn refuses_what_would_break_out_of_a_line_or_a_quote() {
        let mut keyboard = german();
        keyboard.xkb_variant = "x\"\nKEYMAP=us".to_owned();
        assert!(!keyboard.is_well_formed());
        let mut keyboard = german();
        keyboard.console_keymap = "../../etc/shadow".to_owned();
        assert!(!keyboard.is_well_formed());
        assert!(german().is_well_formed());
    }
}
