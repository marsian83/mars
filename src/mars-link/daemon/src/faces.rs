use std::collections::HashMap;
use std::fs;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;
use std::path::PathBuf;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use mars_link_core::write_private_atomic;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use sha2::Digest;
use sha2::Sha256;
use zbus::zvariant::Type;

use crate::state_files::read_json;

const DIR: &str = "faces";
const OLD_TOLD_FILE: &str = "faces.json";
const PICTURE_EXTENSION: &str = "jpg";
const MOST_COLOURS: usize = 3;
const MOST_PICTURE_BYTES: usize = 512 * 1024;
pub(crate) const JPEG_START: &[u8] = &[0xff, 0xd8, 0xff];
const HASH_BYTES: usize = 8;
const PRIVATE_DIR: u32 = 0o700;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Face {
    pub(crate) colours: Vec<String>,
    pub(crate) picture: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub(crate) struct FaceRow {
    key: String,
    colours: Vec<String>,
    picture: String,
}

impl FaceRow {
    #[cfg(test)]
    pub(crate) fn new(key: &str, colours: &[&str], picture: &str) -> Self {
        Self {
            key: key.to_owned(),
            colours: colours.iter().map(|colour| (*colour).to_owned()).collect(),
            picture: picture.to_owned(),
        }
    }

    #[cfg(test)]
    pub(crate) fn picture(&self) -> &str {
        &self.picture
    }
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Told {
    pub(crate) changed: bool,
    pub(crate) ask: Option<String>,
}

#[derive(Clone)]
pub(crate) struct Pictures {
    dir: PathBuf,
}

impl Pictures {
    pub(crate) fn new(state_dir: &Path) -> Self {
        Self {
            dir: state_dir.join(DIR),
        }
    }

    pub(crate) fn told_before(&self) -> HashMap<String, Face> {
        read_json(&self.told_file())
            .unwrap_or_else(|error| {
                log::warn!("faces: {OLD_TOLD_FILE} could not be read: {error}");
                None
            })
            .unwrap_or_default()
    }

    pub(crate) fn drop_told_before(&self) {
        fs::remove_file(self.told_file()).ok();
    }

    fn told_file(&self) -> PathBuf {
        self.dir.join(OLD_TOLD_FILE)
    }

    pub(crate) fn missing(&self, device: &str, face: &Face) -> Option<String> {
        (!face.picture.is_empty() && !self.path(device, &face.picture).exists())
            .then(|| face.picture.clone())
    }

    pub(crate) fn row(&self, key: &str, face: &Face) -> FaceRow {
        let path = self.path(key, &face.picture);
        let picture = if face.picture.is_empty() || !path.exists() {
            String::new()
        } else {
            path.to_string_lossy().into_owned()
        };
        FaceRow {
            key: key.to_owned(),
            colours: face.colours.clone(),
            picture,
        }
    }

    pub(crate) fn save(&self, device: &str, face: &Face, body: &Value) -> bool {
        let Some(hash) = body.get("picture").and_then(Value::as_str) else {
            return false;
        };
        if face.picture != hash {
            return false;
        }
        let Some(bytes) = body
            .get("jpeg")
            .and_then(Value::as_str)
            .and_then(|text| STANDARD.decode(text).ok())
        else {
            return false;
        };
        if bytes.len() > MOST_PICTURE_BYTES
            || !bytes.starts_with(JPEG_START)
            || hash_of(&bytes) != hash
        {
            log::debug!("faces: {device} sent a picture that doesn't match what it told");
            return false;
        }
        if let Err(error) = self.write(device, hash, &bytes) {
            log::warn!("faces: {device}'s picture could not be saved: {error}");
            return false;
        }
        true
    }

    fn path(&self, device: &str, hash: &str) -> PathBuf {
        self.dir
            .join(format!("{device}-{hash}.{PICTURE_EXTENSION}"))
    }

    fn write(&self, device: &str, hash: &str, bytes: &[u8]) -> io::Result<()> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(PRIVATE_DIR)
            .create(&self.dir)?;
        write_private_atomic(&self.path(device, hash), bytes)
    }

    pub(crate) fn drop_all_but(&self, device: &str, keep: &str) {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        let prefix = format!("{device}-");
        let kept = format!("{device}-{keep}.{PICTURE_EXTENSION}");
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(&prefix) && (keep.is_empty() || name != kept) {
                fs::remove_file(entry.path()).ok();
            }
        }
    }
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
    if colours.len() > MOST_COLOURS {
        return None;
    }
    let picture = match body.get("picture") {
        None | Some(Value::Null) => String::new(),
        Some(value) => value.as_str().filter(|text| is_hash(text))?.to_owned(),
    };
    Some(Face { colours, picture })
}

fn is_colour(text: &str) -> bool {
    text.len() == 7
        && text.starts_with('#')
        && text[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(crate) fn is_hash(text: &str) -> bool {
    text.len() == HASH_BYTES * 2
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

pub(crate) fn hash_of(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let start: [u8; HASH_BYTES] = std::array::from_fn(|index| digest[index]);
    format!("{:016x}", u64::from_be_bytes(start))
}
