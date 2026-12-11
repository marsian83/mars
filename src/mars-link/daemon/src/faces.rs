use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use zbus::zvariant::Type;

use crate::state_files::read_json;

const OLD_DIR: &str = "faces";
const OLD_TOLD_FILE: &str = "faces.json";
const MOST_COLOURS: usize = 3;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Face {
    pub(crate) colours: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub(crate) struct FaceRow {
    key: String,
    colours: Vec<String>,
}

impl FaceRow {
    pub(crate) fn new(key: &str, face: &Face) -> Self {
        Self {
            key: key.to_owned(),
            colours: face.colours.clone(),
        }
    }
}

pub(crate) fn told_before(state_dir: &Path) -> HashMap<String, Face> {
    read_json(&old_told_file(state_dir))
        .unwrap_or_else(|error| {
            log::warn!("faces: {OLD_TOLD_FILE} could not be read: {error}");
            None
        })
        .unwrap_or_default()
}

pub(crate) fn drop_old_folder(state_dir: &Path) {
    fs::remove_dir_all(state_dir.join(OLD_DIR)).ok();
}

fn old_told_file(state_dir: &Path) -> PathBuf {
    state_dir.join(OLD_DIR).join(OLD_TOLD_FILE)
}

pub(crate) fn face_of(body: &Value) -> Option<Face> {
    let colours = body
        .get("colours")?
        .as_array()?
        .iter()
        .map(|colour| {
            colour
                .as_str()
                .filter(|text| is_colour(text))
                .map(str::to_ascii_lowercase)
        })
        .collect::<Option<Vec<_>>>()?;
    (colours.len() <= MOST_COLOURS).then_some(Face { colours })
}

fn is_colour(text: &str) -> bool {
    text.len() == 7
        && text.starts_with('#')
        && text[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
}
