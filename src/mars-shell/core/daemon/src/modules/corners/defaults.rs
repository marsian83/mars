use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::PathBuf;

use thiserror::Error;
use toml_edit::{DocumentMut, Item, Table, TomlError};

use super::level::Level;
use crate::modules::theme::schemes;

const DEFAULTS_FILE: &str = "corners.toml";
const SHAPE: &str = "power";
const LEVELS: &str = "levels";
const LARGEST_SHARE: f64 = 4.0;
const NO_PILL_LIMIT: f64 = 0.5;

pub(super) type Sizes = BTreeMap<String, i64>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Shares {
    pub window: f64,
    pub card: f64,
    pub controls: f64,
    pub pill_limit: f64,
}

impl Shares {
    const OF_DEFAULT: Shares = Shares {
        window: 1.0,
        card: 1.0,
        controls: 1.0,
        pill_limit: NO_PILL_LIMIT,
    };
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Defaults {
    pub sizes: Sizes,
    sharp: Shares,
    rounder: Shares,
}

impl Defaults {
    #[must_use]
    pub(super) fn shares(&self, level: Level) -> Shares {
        match level {
            Level::Sharp => self.sharp,
            Level::Default => Shares::OF_DEFAULT,
            Level::Rounder => self.rounder,
        }
    }
}

#[derive(Debug, Error)]
pub(super) enum DefaultsError {
    #[error("no theme folder: mars-theme isn't linked from the repo")]
    NoThemeFolder,
    #[error("{}: {source}", path.display())]
    Unreadable { path: PathBuf, source: io::Error },
    #[error("{} isn't TOML: {source}", path.display())]
    Broken { path: PathBuf, source: TomlError },
}

pub(super) fn defaults() -> Result<Defaults, DefaultsError> {
    let path = schemes::source_dir()
        .ok_or(DefaultsError::NoThemeFolder)?
        .join(DEFAULTS_FILE);
    let text = fs::read_to_string(&path).map_err(|source| DefaultsError::Unreadable {
        path: path.clone(),
        source,
    })?;
    let document: DocumentMut = text
        .parse()
        .map_err(|source| DefaultsError::Broken { path, source })?;
    Ok(defaults_in(&document))
}

#[must_use]
pub(super) fn defaults_in(document: &DocumentMut) -> Defaults {
    let levels = document.get(LEVELS).and_then(Item::as_table);
    let level = |level: Level| {
        shares_in(
            levels
                .and_then(|levels| levels.get(level.name()))
                .and_then(Item::as_table),
        )
    };
    Defaults {
        sizes: sizes_in(document),
        sharp: level(Level::Sharp),
        rounder: level(Level::Rounder),
    }
}

fn sizes_in(document: &DocumentMut) -> Sizes {
    document
        .iter()
        .filter(|(name, _)| *name != SHAPE)
        .filter_map(|(name, item)| Some((name.to_string(), item.as_integer()?)))
        .collect()
}

fn shares_in(table: Option<&Table>) -> Shares {
    let share = |name: &str, otherwise: f64| {
        table
            .and_then(|table| table.get(name))
            .and_then(|item| {
                item.as_float()
                    .or_else(|| item.as_integer().map(|whole| whole as f64))
            })
            .filter(|share| share.is_finite())
            .map_or(otherwise, |share| share.clamp(0.0, LARGEST_SHARE))
    };
    Shares {
        window: share("window", Shares::OF_DEFAULT.window),
        card: share("card", Shares::OF_DEFAULT.card),
        controls: share("controls", Shares::OF_DEFAULT.controls),
        pill_limit: share("pill_limit", NO_PILL_LIMIT).min(NO_PILL_LIMIT),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "power = 4\nwindow = 16\ncard = 22\n\n[levels.sharp]\nwindow = 0.0\ncontrols = 0.3\n\n[levels.rounder]\nwindow = 1.75\npill_limit = 0.38\n";

    fn parsed() -> Defaults {
        defaults_in(&FILE.parse().unwrap())
    }

    #[test]
    fn the_shape_and_the_levels_are_not_sizes() {
        assert_eq!(
            parsed().sizes,
            Sizes::from([("card".into(), 22), ("window".into(), 16)])
        );
    }

    #[test]
    fn a_level_follows_default_where_its_table_says_nothing() {
        let defaults = parsed();
        assert_eq!(defaults.shares(Level::Default), Shares::OF_DEFAULT);
        assert_eq!(
            defaults.shares(Level::Sharp),
            Shares {
                window: 0.0,
                controls: 0.3,
                ..Shares::OF_DEFAULT
            }
        );
        assert_eq!(
            defaults.shares(Level::Rounder),
            Shares {
                window: 1.75,
                pill_limit: 0.38,
                ..Shares::OF_DEFAULT
            }
        );
    }

    #[test]
    fn a_share_out_of_range_is_held_in_range() {
        let defaults = defaults_in(
            &"[levels.rounder]\nwindow = 99\ncard = -1.0\npill_limit = 0.9\n"
                .parse()
                .unwrap(),
        );
        let rounder = defaults.shares(Level::Rounder);
        assert_eq!(
            (rounder.window, rounder.card, rounder.pill_limit),
            (LARGEST_SHARE, 0.0, NO_PILL_LIMIT)
        );
    }
}
