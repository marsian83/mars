use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::{Captures, Regex};
use toml_edit::{DocumentMut, Item};

use crate::util::colour::Rgba;
use crate::util::py;
use crate::util::xdg;

use super::schemes::{self, ACCENT, BASE_FILE, SchemeError};
use super::settings_file::ThemeChoice;

const SECTIONS: [&str; 2] = ["colors", "terminal"];
const COLORS_TEMPLATE: &str = "templates/colors.css";
const ANSI_COLOURS: usize = 16;

static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\{\{\s*([A-Za-z0-9_]+)(?:\.([a-z]+))?\s*\}\}").expect("a valid pattern")
});

#[derive(Clone, Debug, PartialEq, Eq)]
struct Colour(Rgba);

impl Colour {
    fn from_hex(value: &str) -> Option<Colour> {
        Rgba::from_hex(value).map(Colour)
    }

    fn rgb_digits(&self) -> String {
        format!("{:02X}{:02X}{:02X}", self.0.red, self.0.green, self.0.blue)
    }

    fn formatted(&self, filter: Option<&str>) -> Option<String> {
        let Rgba {
            red,
            green,
            blue,
            alpha,
        } = self.0;
        let rgb = || format!("{red}, {green}, {blue}");
        Some(match filter {
            None => format!("#{}", self.rgb_digits()),
            Some("strip") => self.rgb_digits(),
            Some("rgba") => format!("{}{alpha:02X}", self.rgb_digits()),
            Some("rgb") => rgb(),
            Some("alpha") => three_significant(self.0.alpha_unit()),
            Some("css") if self.0.is_opaque() => format!("#{}", self.rgb_digits()),
            Some("css") => format!(
                "rgba({}, {})",
                rgb(),
                three_significant(self.0.alpha_unit())
            ),
            Some(_) => return None,
        })
    }
}

#[must_use]
fn three_significant(value: f64) -> String {
    if value == 0.0 {
        return "0".to_string();
    }
    let mut decimals = 2;
    let mut scaled = value.abs();
    while scaled < 1.0 {
        scaled *= 10.0;
        decimals += 1;
    }
    let text = format!("{value:.decimals$}");
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    }
}

fn raw_values(
    document: &DocumentMut,
    section: &str,
    into: &mut BTreeMap<String, String>,
    path: &Path,
) -> Result<(), SchemeError> {
    let Some(table) = document.get(section).and_then(Item::as_table) else {
        return Ok(());
    };
    for (key, value) in table {
        let text = value.as_str().ok_or_else(|| SchemeError::Wrong {
            path: path.to_path_buf(),
            what: format!("[{section}] {key}: a string"),
        })?;
        into.insert(key.to_string(), text.to_string());
    }
    Ok(())
}

fn merged_raw(
    source: &Path,
    scheme: &str,
    accent: &str,
) -> Result<BTreeMap<String, String>, SchemeError> {
    let base_path = source.join(BASE_FILE);
    let base = schemes::document_at(&base_path)?;
    let scheme_path = schemes::schemes_dir(source).join(format!("{scheme}.toml"));
    let scheme_document = schemes::document_at(&scheme_path)?;
    let mut raw = BTreeMap::new();
    for section in SECTIONS {
        let mut merged = BTreeMap::new();
        raw_values(&base, section, &mut merged, &base_path)?;
        raw_values(&scheme_document, section, &mut merged, &scheme_path)?;
        for (key, value) in merged {
            if raw.insert(key.clone(), value).is_some() {
                return Err(SchemeError::Wrong {
                    path: scheme_path.clone(),
                    what: format!("'{key}' is defined in both [colors] and [terminal]"),
                });
            }
        }
    }
    if accent != ACCENT {
        if !raw.contains_key(accent) {
            return Err(SchemeError::UnknownRole(accent.to_string()));
        }
        raw.insert(ACCENT.to_string(), accent.to_string());
    }
    Ok(raw)
}

fn is_alpha(digits: &str) -> bool {
    digits.len() == 2 && digits.chars().all(|c| c.is_ascii_hexdigit())
}

fn resolved(raw: &BTreeMap<String, String>, key: &str) -> Option<Colour> {
    let mut seen = Vec::new();
    let mut current = key;
    let mut alpha: Option<u8> = None;
    loop {
        let value = raw.get(current)?;
        if let Some(colour) = Colour::from_hex(value) {
            return Some(Colour(Rgba {
                alpha: alpha.unwrap_or(colour.0.alpha),
                ..colour.0
            }));
        }
        if seen.contains(&current) {
            return None;
        }
        seen.push(current);
        current = match value.split_once('/') {
            Some((name, digits)) if is_alpha(digits) => {
                alpha.get_or_insert_with(|| {
                    u8::from_str_radix(digits, 16).expect("two checked hex digits")
                });
                name
            }
            Some(_) => return None,
            None => value,
        };
    }
}

struct InBetween {
    name: &'static str,
    one: &'static str,
    share: f64,
    other: &'static str,
}

const BLACK: &str = "#000000";

const IN_BETWEEN: [InBetween; 6] = [
    InBetween {
        name: "fg_2",
        one: "fg",
        share: 0.75,
        other: "comment",
    },
    InBetween {
        name: "fg_3",
        one: "fg",
        share: 0.55,
        other: "comment",
    },
    InBetween {
        name: "fg_4",
        one: "fg",
        share: 0.25,
        other: "comment",
    },
    InBetween {
        name: "faint",
        one: "comment",
        share: 0.6,
        other: "overlay",
    },
    InBetween {
        name: "bg_deep",
        one: "bg",
        share: 0.88,
        other: BLACK,
    },
    InBetween {
        name: "bg_deepest",
        one: "bg",
        share: 0.76,
        other: BLACK,
    },
];

fn named_or_literal(raw: &BTreeMap<String, String>, name: &str) -> Option<Colour> {
    resolved(raw, name).or_else(|| Colour::from_hex(name))
}

#[must_use]
fn channel_mixed(one: u8, share: f64, other: u8) -> u8 {
    let mixed = f64::from(one) * share + f64::from(other) * (1.0 - share);
    u8::try_from(py::round(mixed)).expect("a share of two channels is a channel")
}

fn in_between(raw: &BTreeMap<String, String>, shade: &InBetween) -> Option<Colour> {
    let one = named_or_literal(raw, shade.one)?.0;
    let other = named_or_literal(raw, shade.other)?.0;
    Some(Colour(Rgba {
        red: channel_mixed(one.red, shade.share, other.red),
        green: channel_mixed(one.green, shade.share, other.green),
        blue: channel_mixed(one.blue, shade.share, other.blue),
        alpha: u8::MAX,
    }))
}

struct Palette<'raw> {
    raw: &'raw BTreeMap<String, String>,
    shades: BTreeMap<&'static str, Colour>,
}

impl<'raw> Palette<'raw> {
    fn of(raw: &'raw BTreeMap<String, String>) -> Palette<'raw> {
        let shades = IN_BETWEEN
            .iter()
            .filter_map(|shade| Some((shade.name, in_between(raw, shade)?)))
            .collect();
        Palette { raw, shades }
    }

    fn colour(&self, key: &str) -> Option<Colour> {
        match self.shades.get(key) {
            Some(shade) => Some(shade.clone()),
            None => resolved(self.raw, key),
        }
    }
}

fn rendered(template: &str, palette: &Palette<'_>) -> Result<String, String> {
    let mut failure = None;
    let text = PLACEHOLDER.replace_all(template, |found: &Captures<'_>| {
        let key = &found[1];
        let filter = found.get(2).map(|filter| filter.as_str());
        let colour = palette
            .colour(key)
            .and_then(|colour| colour.formatted(filter));
        colour.unwrap_or_else(|| {
            failure.get_or_insert_with(|| found[0].to_string());
            String::new()
        })
    });
    match failure {
        Some(placeholder) => Err(placeholder),
        None => Ok(text.into_owned()),
    }
}

#[must_use]
pub fn theme_dir() -> PathBuf {
    xdg::config().join("mars/theme")
}

#[must_use]
pub fn ansi(source: &Path, scheme: &str) -> Option<Vec<String>> {
    let raw = merged_raw(source, scheme, ACCENT).ok()?;
    (0..ANSI_COLOURS)
        .map(|index| {
            resolved(&raw, &format!("color{index}"))
                .map(|colour| format!("#{}", colour.rgb_digits()))
        })
        .collect()
}

pub fn colors_css(source: &Path, choice: &ThemeChoice) -> Result<String, SchemeError> {
    let scheme = schemes::chosen_scheme(Some(source), choice);
    if !schemes::is_scheme_id(&scheme) {
        return Err(SchemeError::NotFound(scheme));
    }
    let raw = merged_raw(source, &scheme, &schemes::chosen_accent(choice))?;
    let template_path = source.join(COLORS_TEMPLATE);
    let template = std::fs::read_to_string(&template_path).map_err(|error| SchemeError::Io {
        path: template_path.clone(),
        source: error,
    })?;
    rendered(&template, &Palette::of(&raw)).map_err(|placeholder| SchemeError::Wrong {
        path: template_path,
        what: format!("{placeholder} isn't a colour of {scheme}"),
    })
}

#[cfg(test)]
mod tests;
