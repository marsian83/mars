use std::env;
use std::path::PathBuf;

use thiserror::Error;

use mars_picture::Size;

use crate::recolour::{Colour, Palette};

pub(crate) const USAGE: &str =
    "usage: mars-recolour IN OUT [--palette RRGGBB,...] [--strength 0.85] [--cover WIDTHxHEIGHT]";
const DEFAULT_STRENGTH: f32 = 0.85;

#[derive(Debug, Error)]
pub(crate) enum ArgumentError {
    #[error("{0} needs a value")]
    MissingValue(String),
    #[error("unknown argument {0:?}")]
    Unknown(String),
    #[error("IN and OUT are both needed")]
    MissingPaths,
    #[error("--palette or --cover is needed")]
    NothingToDo,
    #[error("--palette is empty")]
    EmptyPalette,
    #[error("--cover {0:?} is not WIDTHxHEIGHT")]
    BadSize(String),
    #[error("{0:?} is not a colour (RRGGBB or #RRGGBB)")]
    BadColour(String),
    #[error("--strength {0:?} is not a number from 0 to 1")]
    BadStrength(String),
}

pub(crate) struct Arguments {
    pub input: PathBuf,
    pub output: PathBuf,
    pub palette: Option<Palette>,
    pub strength: f32,
    pub cover: Option<Size>,
}

impl Arguments {
    pub(crate) fn from_args() -> Result<Arguments, ArgumentError> {
        let mut paths = Vec::new();
        let mut palette = None;
        let mut strength = DEFAULT_STRENGTH;
        let mut cover = None;
        let mut args = env::args_os().skip(1);
        while let Some(arg) = args.next() {
            let text = arg.to_string_lossy().into_owned();
            let mut value = || {
                args.next()
                    .map(|value| value.to_string_lossy().into_owned())
                    .ok_or_else(|| ArgumentError::MissingValue(text.clone()))
            };
            match text.as_str() {
                "--palette" => palette = Some(palette_of(&value()?)?),
                "--strength" => strength = strength_of(&value()?)?,
                "--cover" => cover = Some(size_of(&value()?)?),
                flag if flag.starts_with("--") => return Err(ArgumentError::Unknown(text)),
                _ => paths.push(PathBuf::from(arg)),
            }
        }
        let [input, output] =
            <[PathBuf; 2]>::try_from(paths).map_err(|_| ArgumentError::MissingPaths)?;
        if palette.is_none() && cover.is_none() {
            return Err(ArgumentError::NothingToDo);
        }
        Ok(Arguments {
            input,
            output,
            palette,
            strength,
            cover,
        })
    }
}

fn palette_of(list: &str) -> Result<Palette, ArgumentError> {
    let colours: Vec<Colour> = list
        .split(',')
        .map(|hex| Colour::from_hex(hex).ok_or_else(|| ArgumentError::BadColour(hex.to_string())))
        .collect::<Result<_, _>>()?;
    Palette::new(colours).ok_or(ArgumentError::EmptyPalette)
}

fn strength_of(text: &str) -> Result<f32, ArgumentError> {
    let strength: f32 = text
        .parse()
        .map_err(|_| ArgumentError::BadStrength(text.to_string()))?;
    if (0.0..=1.0).contains(&strength) {
        Ok(strength)
    } else {
        Err(ArgumentError::BadStrength(text.to_string()))
    }
}

fn size_of(text: &str) -> Result<Size, ArgumentError> {
    let bad = || ArgumentError::BadSize(text.to_string());
    let (width, height) = text.split_once('x').ok_or_else(bad)?;
    let size = Size {
        width: width.parse().map_err(|_| bad())?,
        height: height.parse().map_err(|_| bad())?,
    };
    if size.width == 0 || size.height == 0 {
        return Err(bad());
    }
    Ok(size)
}
