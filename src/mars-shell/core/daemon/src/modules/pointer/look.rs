use serde_json::{Value, json};
use sha1::{Digest, Sha1};

use super::catalog::{Catalog, Colour, PointerTheme, Recolouring, Vendored};
use super::choice::{CUSTOM, Colouring, DEFAULT_THEME, PointerChoice, PointerSize};
use mars_fetch::http;

pub(super) const INSTALL_PREFIX: &str = "mars-pointer-";
const INSTALL_HASH_DIGITS: usize = 8;
const BUILDER_REVISION: u32 = 2;

pub(super) fn generated_name(name: &str) -> bool {
    name.strip_prefix(INSTALL_PREFIX).is_some_and(|suffix| {
        suffix.len() == INSTALL_HASH_DIGITS && suffix.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Look {
    pub theme: PointerTheme,
    pub colour: Colour,
    pub recolouring: Option<Recolouring>,
    pub size: PointerSize,
    pub choice: PointerChoice,
}

impl Look {
    #[must_use]
    pub(super) fn exact(catalog: &Catalog, choice: &PointerChoice) -> Option<Look> {
        let theme = catalog.theme(&choice.theme)?;
        Look::in_theme(theme, choice)
    }

    #[must_use]
    pub(super) fn in_effect(catalog: &Catalog, choice: &PointerChoice) -> Option<Look> {
        let theme = catalog
            .theme(&choice.theme)
            .or_else(|| catalog.theme(DEFAULT_THEME))
            .or_else(|| catalog.first())?;
        Look::in_theme(theme, choice).or_else(|| {
            let first = PointerChoice {
                theme: theme.id.clone(),
                colouring: Colouring::Listed(theme.first_colour().id.clone()),
                size: choice.size,
            };
            Look::in_theme(theme, &first)
        })
    }

    #[must_use]
    pub(super) fn chosen(catalog: &Catalog, choice: &PointerChoice) -> Option<Look> {
        catalog.theme(&choice.theme)?;
        Look::in_effect(catalog, choice)
    }

    fn in_theme(theme: &PointerTheme, choice: &PointerChoice) -> Option<Look> {
        let (colour, recolouring) = match &choice.colouring {
            Colouring::Listed(id) => {
                let colour = theme.colour(id)?;
                (colour, colour.recolouring.clone())
            }
            Colouring::Custom(custom) => (
                theme.recolouring_colour()?,
                Some(Recolouring {
                    fill: custom.fill.clone(),
                    outline: custom.outline.clone(),
                    ring: custom.outline.clone(),
                }),
            ),
        };
        Some(Look {
            theme: theme.clone(),
            colour: colour.clone(),
            recolouring,
            size: choice.size,
            choice: PointerChoice {
                theme: theme.id.clone(),
                colouring: choice.colouring.clone(),
                size: choice.size,
            },
        })
    }

    #[must_use]
    pub(super) fn install_name(&self) -> String {
        let colouring = match &self.choice.colouring {
            Colouring::Listed(id) => id.as_str(),
            Colouring::Custom(_) => CUSTOM,
        };
        let colours = self
            .recolouring
            .as_ref()
            .map_or_else(String::new, |recolouring| {
                format!(
                    "{} {} {}",
                    recolouring.fill, recolouring.outline, recolouring.ring
                )
            });
        let described = format!(
            "{BUILDER_REVISION}\n{}\n{}\n{colouring}\n{colours}",
            self.theme.id, self.theme.commit
        );
        let hash = http::hex(&Sha1::digest(described.as_bytes()));
        format!("{INSTALL_PREFIX}{}", &hash[..INSTALL_HASH_DIGITS])
    }

    #[must_use]
    pub(super) fn vendored(&self) -> Option<&Vendored> {
        self.recolouring.as_ref()?;
        self.theme.vendored.as_ref()
    }

    #[must_use]
    pub(super) fn busy_json(&self) -> Value {
        let colour = match &self.choice.colouring {
            Colouring::Listed(id) => id.as_str(),
            Colouring::Custom(_) => CUSTOM,
        };
        json!({"theme": self.theme.id, "colour": colour})
    }
}
