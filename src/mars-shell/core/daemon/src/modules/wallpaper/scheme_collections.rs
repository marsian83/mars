use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

use super::fit::Fit;
use crate::hub::Hub;
use crate::modules::theme::schemes::SCHEMES_TOPIC;
use mars_wallpaper_collections::is_inside;

#[derive(Debug, Default)]
pub(super) struct SchemeCollections {
    schemes: BTreeMap<String, Vec<String>>,
    recolour: Vec<String>,
}

#[derive(Default, Deserialize)]
struct Listing {
    #[serde(default)]
    schemes: Vec<ListedScheme>,
    #[serde(default)]
    recolour: Vec<String>,
}

#[derive(Deserialize)]
struct ListedScheme {
    id: String,
    wallpapers: Vec<String>,
}

impl SchemeCollections {
    #[must_use]
    pub(super) fn published(hub: &Hub) -> SchemeCollections {
        hub.get(SCHEMES_TOPIC)
            .map(SchemeCollections::from_listing)
            .unwrap_or_default()
    }

    #[must_use]
    pub(super) fn from_listing(listing: Value) -> SchemeCollections {
        let listing: Listing = serde_json::from_value(listing).unwrap_or_else(|error| {
            log::warn!("{SCHEMES_TOPIC}: {error}");
            Listing::default()
        });
        SchemeCollections {
            schemes: listing
                .schemes
                .into_iter()
                .map(|scheme| (scheme.id, scheme.wallpapers))
                .collect(),
            recolour: listing.recolour,
        }
    }

    #[must_use]
    pub(super) fn of_scheme(&self, scheme: &str) -> Option<&[String]> {
        self.schemes.get(scheme).map(Vec::as_slice)
    }

    #[must_use]
    pub(super) fn schemes_made_for(&self, origin: &str) -> Vec<&str> {
        self.schemes
            .iter()
            .filter(|(_, collections)| Fit::of(origin, collections) == Fit::MadeForScheme)
            .map(|(scheme, _)| scheme.as_str())
            .collect()
    }

    #[must_use]
    pub(super) fn offers_by_default(&self, origin: &str) -> bool {
        self.schemes
            .values()
            .flatten()
            .chain(&self.recolour)
            .any(|collection| is_inside(origin, collection))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn published() -> SchemeCollections {
        SchemeCollections::from_listing(json!({
            "schemes": [
                {"id": "dracula", "wallpapers": ["dharmx/walls/outrun"]},
                {"id": "nord", "wallpapers": ["theistic/nordic-wallpapers"]},
                {"id": "nord-light", "wallpapers": ["theistic/nordic-wallpapers"]},
            ],
            "recolour": ["alice/walls"],
        }))
    }

    #[test]
    fn a_picture_names_every_scheme_whose_collections_hold_it() {
        let collections = published();
        assert_eq!(
            collections.schemes_made_for("theistic/nordic-wallpapers/a.png"),
            ["nord", "nord-light"]
        );
        assert_eq!(
            collections.schemes_made_for("dharmx/walls/outrun/city.png"),
            ["dracula"]
        );
        assert!(
            collections
                .schemes_made_for("dharmx/walls/abstract/a.png")
                .is_empty()
        );
    }

    #[test]
    fn the_schemes_and_recolour_collections_are_offered_by_default() {
        let collections = published();
        assert!(collections.offers_by_default("dharmx/walls/outrun/city.png"));
        assert!(collections.offers_by_default("alice/walls/sky/a.png"));
        assert!(!collections.offers_by_default("dharmx/walls/abstract/a.png"));
        assert!(!collections.offers_by_default("bob/mine/a.png"));
    }
}
