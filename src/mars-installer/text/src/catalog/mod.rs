mod keyboards;
mod themes;
mod zones;

use std::fs;
use std::path::Path;

use jiff::tz;

pub(crate) use keyboards::Keyboard;
pub(crate) use themes::Theme;
pub(crate) use zones::Place;
pub(crate) use zones::Zone;

use crate::words::LANGUAGES;
use crate::words::Language;

const XKB_RULES: &str = "/usr/share/X11/xkb/rules/base.xml";
const CONSOLE_KEYMAPS: &str = "/usr/share/systemd/kbd-model-map";
const SUPPORTED_LOCALES: &str = "/usr/share/i18n/SUPPORTED";
const ZONE_TABLE: &str = "/usr/share/zoneinfo/zone.tab";
const COUNTRY_TABLE: &str = "/usr/share/zoneinfo/iso3166.tab";
const LOCALTIME: &str = "/etc/localtime";
const THEMES_DIR: &str = "themes";
const UNICODE_CHARSET: &str = "UTF-8";

pub(crate) struct Catalog {
    pub(crate) keyboards: Vec<Keyboard>,
    pub(crate) zones: Vec<Zone>,
    pub(crate) languages: Vec<Language>,
    pub(crate) themes: Vec<Theme>,
    pub(crate) live_zone: Option<String>,
    pub(crate) wifi: bool,
}

impl Catalog {
    #[must_use]
    pub(crate) fn read(data: &Path, wifi: bool) -> Self {
        let read = |path: &str| fs::read_to_string(path).unwrap_or_default();
        let places = zones::places_of(&read(ZONE_TABLE), &read(COUNTRY_TABLE));
        Self {
            keyboards: keyboards::keyboards_of(&read(XKB_RULES), &read(CONSOLE_KEYMAPS)),
            zones: zones_of(places),
            languages: languages_of(&read(SUPPORTED_LOCALES)),
            themes: themes::read_themes(&data.join(THEMES_DIR)),
            live_zone: fs::read_link(LOCALTIME)
                .ok()
                .and_then(|target| zones::zone_named(&target.to_string_lossy())),
            wifi,
        }
    }

    #[must_use]
    pub(crate) fn keyboard(&self, id: &str) -> Option<&Keyboard> {
        self.keyboards.iter().find(|keyboard| keyboard.id == id)
    }

    #[must_use]
    pub(crate) fn zone(&self, id: &str) -> Option<&Zone> {
        self.zones.iter().find(|zone| zone.place.id == id)
    }
}

fn zones_of(places: Vec<Place>) -> Vec<Zone> {
    places
        .into_iter()
        .filter_map(|place| {
            let tz = tz::db().get(&place.id).ok()?;
            Some(Zone { place, tz })
        })
        .collect()
}

#[must_use]
pub(crate) fn languages_of(supported: &str) -> Vec<Language> {
    let locales: Vec<&str> = supported
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let locale = fields.next()?;
            (fields.next() == Some(UNICODE_CHARSET)).then_some(locale)
        })
        .collect();
    if locales.is_empty() {
        return LANGUAGES.to_vec();
    }
    LANGUAGES
        .into_iter()
        .filter(|language| locales.contains(&language.locale))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_are_the_ones_the_stick_has_locales_for() {
        let languages = languages_of("de_DE.UTF-8 UTF-8\nde_DE ISO-8859-1\nen_US.UTF-8 UTF-8\n");
        let locales: Vec<&str> = languages.iter().map(|language| language.locale).collect();
        assert_eq!(locales, ["en_US.UTF-8", "de_DE.UTF-8"]);
        assert_eq!(languages_of("").len(), LANGUAGES.len());
    }
}
