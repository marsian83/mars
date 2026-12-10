use std::str::FromStr;

use serde::Serialize;
use thiserror::Error;

pub(super) const CHOICES: &str = "sharp, default or rounder";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Level {
    Sharp,
    #[default]
    Default,
    Rounder,
}

#[derive(Debug, Error)]
#[error("no corner level {0} ({CHOICES})")]
pub(super) struct UnknownLevel(String);

impl Level {
    const ALL: [Level; 3] = [Level::Sharp, Level::Default, Level::Rounder];

    #[must_use]
    pub(super) fn name(self) -> &'static str {
        match self {
            Level::Sharp => "sharp",
            Level::Default => "default",
            Level::Rounder => "rounder",
        }
    }
}

impl FromStr for Level {
    type Err = UnknownLevel;

    fn from_str(name: &str) -> Result<Level, UnknownLevel> {
        Level::ALL
            .into_iter()
            .find(|level| level.name() == name)
            .ok_or_else(|| UnknownLevel(name.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_reads_back_from_its_name() {
        for level in Level::ALL {
            assert_eq!(level.name().parse::<Level>().unwrap(), level);
        }
        assert!("round".parse::<Level>().is_err());
    }
}
