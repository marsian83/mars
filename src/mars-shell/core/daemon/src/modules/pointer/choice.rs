use serde_json::{Value, json};

use super::catalog::{Catalog, PointerTheme};
use super::hex_colour::HexColour;
use crate::mailbox::CmdError;
use crate::modules::theme::settings_file::{
    Entry, POINTER_COLOUR, POINTER_FILL, POINTER_OUTLINE, POINTER_SIZE, POINTER_THEME,
    PointerSetting,
};

pub(super) const DEFAULT_THEME: &str = "bibata-modern";
pub(super) const DEFAULT_COLOUR: &str = "classic";
pub(super) const CUSTOM: &str = "custom";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct PointerSize(u32);

impl PointerSize {
    pub(super) const SMALLEST: PointerSize = PointerSize(24);
    pub(super) const LARGEST: PointerSize = PointerSize(96);
    pub(super) const DEFAULT: PointerSize = PointerSize(32);

    #[must_use]
    pub(super) fn px(self) -> u32 {
        self.0
    }

    #[must_use]
    pub(super) fn limits_json() -> Value {
        json!({
            "smallest": PointerSize::SMALLEST.px(),
            "largest": PointerSize::LARGEST.px(),
            "default": PointerSize::DEFAULT.px(),
        })
    }

    #[must_use]
    pub(super) fn from_px(px: i64) -> Option<PointerSize> {
        let px = u32::try_from(px).ok()?;
        (PointerSize::SMALLEST.0..=PointerSize::LARGEST.0)
            .contains(&px)
            .then_some(PointerSize(px))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct CustomColours {
    pub fill: HexColour,
    pub outline: HexColour,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Colouring {
    Listed(String),
    Custom(CustomColours),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct PointerChoice {
    pub theme: String,
    pub colouring: Colouring,
    pub size: PointerSize,
}

impl Default for PointerChoice {
    fn default() -> PointerChoice {
        PointerChoice {
            theme: DEFAULT_THEME.to_string(),
            colouring: Colouring::Listed(DEFAULT_COLOUR.to_string()),
            size: PointerSize::DEFAULT,
        }
    }
}

impl PointerChoice {
    #[must_use]
    pub(super) fn from_setting(setting: &PointerSetting) -> PointerChoice {
        let defaults = PointerChoice::default();
        let parsed = |text: Option<&str>| text.and_then(|text| text.parse::<HexColour>().ok());
        let colouring = match setting.colour.as_deref() {
            Some(CUSTOM) => match (
                parsed(setting.fill.as_deref()),
                parsed(setting.outline.as_deref()),
            ) {
                (Some(fill), Some(outline)) => Colouring::Custom(CustomColours { fill, outline }),
                _ => defaults.colouring,
            },
            Some(id) => Colouring::Listed(id.to_string()),
            None => defaults.colouring,
        };
        PointerChoice {
            theme: setting.theme.clone().unwrap_or(defaults.theme),
            colouring,
            size: setting
                .size
                .and_then(PointerSize::from_px)
                .unwrap_or(defaults.size),
        }
    }

    #[must_use]
    pub(super) fn entries(&self) -> Vec<(&'static str, Entry)> {
        let size = Entry::Integer(i64::from(self.size.px()));
        let (colour, fill, outline) = match &self.colouring {
            Colouring::Listed(id) => (Entry::Text(id.clone()), Entry::Absent, Entry::Absent),
            Colouring::Custom(custom) => (
                Entry::Text(CUSTOM.to_string()),
                Entry::Text(custom.fill.to_string()),
                Entry::Text(custom.outline.to_string()),
            ),
        };
        vec![
            (POINTER_THEME, Entry::Text(self.theme.clone())),
            (POINTER_COLOUR, colour),
            (POINTER_FILL, fill),
            (POINTER_OUTLINE, outline),
            (POINTER_SIZE, size),
        ]
    }

    #[must_use]
    pub(super) fn as_json(&self) -> Value {
        let mut shown = json!({"theme": self.theme, "size": self.size.px()});
        match &self.colouring {
            Colouring::Listed(id) => shown["colour"] = json!(id),
            Colouring::Custom(custom) => {
                shown["colour"] = json!(CUSTOM);
                shown["fill"] = json!(custom.fill.as_str());
                shown["outline"] = json!(custom.outline.as_str());
            }
        }
        shown
    }

    pub(super) fn tried(&self, args: &Value, catalog: &Catalog) -> Result<PointerChoice, CmdError> {
        let theme_id = match args.get("theme") {
            None => self.theme.clone(),
            Some(asked) => asked
                .as_str()
                .map(String::from)
                .ok_or_else(|| CmdError::bad_request("theme: a pointer theme's id".into()))?,
        };
        let theme = catalog
            .theme(&theme_id)
            .ok_or_else(|| CmdError::not_found(format!("no pointer theme {theme_id}")))?;
        let size = match args.get("size") {
            None => self.size,
            Some(asked) => size_asked(asked)?,
        };
        let colouring = self.colouring_tried(args, theme)?;
        Ok(PointerChoice {
            theme: theme_id,
            colouring,
            size,
        })
    }

    fn colouring_tried(&self, args: &Value, theme: &PointerTheme) -> Result<Colouring, CmdError> {
        let fill = colour_asked(args, "fill")?;
        let outline = colour_asked(args, "outline")?;
        let asked = match args.get("colour") {
            None if fill.is_some() || outline.is_some() => Some(CUSTOM),
            None => None,
            Some(colour) => Some(
                colour
                    .as_str()
                    .ok_or_else(|| CmdError::bad_request("colour: a colour's id".into()))?,
            ),
        };
        let colouring = match asked {
            Some(CUSTOM) => Colouring::Custom(self.custom_tried(fill, outline)?),
            Some(id) => Colouring::Listed(id.to_string()),
            None => self.colouring_kept_for(theme),
        };
        let refusal = match &colouring {
            Colouring::Listed(id) if theme.colour(id).is_none() => Some(CmdError::not_found(
                format!("{} has no colour {id}", theme.name),
            )),
            Colouring::Custom(_) if theme.recolouring_colour().is_none() => Some(
                CmdError::bad_request(format!("{} has no custom colours", theme.name)),
            ),
            Colouring::Listed(_) | Colouring::Custom(_) => None,
        };
        match refusal {
            Some(refusal) => Err(refusal),
            None => Ok(colouring),
        }
    }

    fn custom_tried(
        &self,
        fill: Option<HexColour>,
        outline: Option<HexColour>,
    ) -> Result<CustomColours, CmdError> {
        let kept = match &self.colouring {
            Colouring::Custom(custom) => Some(custom),
            Colouring::Listed(_) => None,
        };
        let fill = fill.or_else(|| Some(kept?.fill.clone()));
        let outline = outline.or_else(|| Some(kept?.outline.clone()));
        match (fill, outline) {
            (Some(fill), Some(outline)) => Ok(CustomColours { fill, outline }),
            _ => Err(CmdError::bad_request(
                "custom colours need both fill and outline".into(),
            )),
        }
    }

    fn colouring_kept_for(&self, theme: &PointerTheme) -> Colouring {
        let kept = match &self.colouring {
            Colouring::Listed(id) => theme.colour(id).is_some(),
            Colouring::Custom(_) => theme.recolouring_colour().is_some(),
        };
        if kept {
            self.colouring.clone()
        } else {
            Colouring::Listed(theme.first_colour().id.clone())
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "the size is rounded and inside the pointer sizes before it is cast"
)]
pub(super) fn size_asked(asked: &Value) -> Result<PointerSize, CmdError> {
    let smallest = PointerSize::SMALLEST.px();
    let largest = PointerSize::LARGEST.px();
    let wrong = || CmdError::bad_request(format!("size: {smallest} to {largest} px"));
    let px = asked.as_f64().ok_or_else(wrong)?.round();
    if !(f64::from(smallest)..=f64::from(largest)).contains(&px) {
        return Err(wrong());
    }
    PointerSize::from_px(px as i64).ok_or_else(wrong)
}

fn colour_asked(args: &Value, key: &str) -> Result<Option<HexColour>, CmdError> {
    let Some(asked) = args.get(key) else {
        return Ok(None);
    };
    asked
        .as_str()
        .and_then(|text| text.parse().ok())
        .map(Some)
        .ok_or_else(|| CmdError::bad_request(format!("{key}: a colour like #RRGGBB")))
}
