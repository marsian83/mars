mod keyboards;
mod zones;

use std::collections::HashMap;
use std::fs;

use mars_install_proto::CatalogKeyboard;
use mars_install_proto::CatalogTheme;
use mars_install_proto::CatalogZone;

pub(crate) use keyboards::Keyboard;
#[cfg(test)]
pub(crate) use zones::Place;
pub(crate) use zones::Zone;

use crate::words::LANGUAGES;
use crate::words::Language;

const COUNTRY_TABLE: &str = "/usr/share/zoneinfo/iso3166.tab";
const LOCALTIME: &str = "/etc/localtime";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Theme {
    pub(crate) id: String,
    pub(crate) name: String,
}

pub(crate) struct Learned {
    pub(crate) keyboards: Vec<CatalogKeyboard>,
    pub(crate) zones: Vec<CatalogZone>,
    pub(crate) locales: Vec<String>,
    pub(crate) themes: Vec<CatalogTheme>,
}

pub(crate) struct Catalog {
    pub(crate) keyboards: Vec<Keyboard>,
    pub(crate) zones: Vec<Zone>,
    pub(crate) languages: Vec<Language>,
    pub(crate) themes: Vec<Theme>,
    pub(crate) countries: HashMap<String, String>,
    pub(crate) live_zone: Option<String>,
    pub(crate) wifi: bool,
}

impl Catalog {
    #[must_use]
    pub(crate) fn read(wifi: bool) -> Self {
        Self {
            keyboards: Vec::new(),
            zones: Vec::new(),
            languages: LANGUAGES.to_vec(),
            themes: Vec::new(),
            countries: zones::countries_of(&fs::read_to_string(COUNTRY_TABLE).unwrap_or_default()),
            live_zone: fs::read_link(LOCALTIME)
                .ok()
                .and_then(|target| zones::zone_named(&target.to_string_lossy())),
            wifi,
        }
    }

    pub(crate) fn learn(&mut self, learned: Learned) {
        self.keyboards = learned.keyboards.into_iter().map(Keyboard::from).collect();
        self.zones = zones::zones_of(learned.zones, &self.countries);
        self.languages = languages_of(&learned.locales);
        self.themes = learned
            .themes
            .into_iter()
            .map(|theme| Theme {
                id: theme.id,
                name: theme.name,
            })
            .collect();
    }

    #[must_use]
    pub(crate) fn keyboard_of(&self, layout: &str, variant: &str) -> Option<&Keyboard> {
        self.keyboards
            .iter()
            .find(|keyboard| keyboard.layout == layout && keyboard.variant == variant)
    }

    #[must_use]
    pub(crate) fn theme(&self, id: &str) -> Option<&Theme> {
        self.themes.iter().find(|theme| theme.id == id)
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

#[must_use]
fn languages_of(locales: &[String]) -> Vec<Language> {
    LANGUAGES
        .into_iter()
        .filter(|language| locales.iter().any(|locale| locale == language.locale))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_are_the_ones_the_engine_offers_locales_for() {
        let languages = languages_of(&["de_DE.UTF-8".to_owned(), "en_US.UTF-8".to_owned()]);
        let locales: Vec<&str> = languages.iter().map(|language| language.locale).collect();
        assert_eq!(locales, ["en_US.UTF-8", "de_DE.UTF-8"]);
    }
}
