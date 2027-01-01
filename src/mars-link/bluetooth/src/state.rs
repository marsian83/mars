use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::path::PathBuf;

use serde::Deserialize;
use serde::Serialize;

const TOKEN_BYTES: usize = 16;
const OWNER_ONLY: u32 = 0o600;
const STAGING_SUFFIX: &str = ".new";
const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    #[serde(default)]
    pub tokens: BTreeMap<String, String>,
    #[serde(default)]
    pub owners: BTreeMap<String, String>,
    #[serde(default)]
    pub unclaimed: BTreeMap<String, u64>,
    #[serde(default)]
    pub forgotten: BTreeSet<String>,
    #[serde(default)]
    pub sound: BTreeSet<String>,
}

impl Saved {
    #[must_use]
    pub fn load(path: &Path) -> Saved {
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                log::warn!("{} doesn't read, starting afresh: {error}", path.display());
                Saved::default()
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Saved::default(),
            Err(error) => {
                log::warn!("{} can't be read: {error}", path.display());
                Saved::default()
            }
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let mut text = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        text.push(b'\n');
        let mut part = path.as_os_str().to_owned();
        part.push(STAGING_SUFFIX);
        let part = PathBuf::from(part);
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(OWNER_ONLY)
            .open(&part)?;
        file.write_all(&text)?;
        file.sync_all()?;
        fs::rename(&part, path)
    }

    pub fn token(&mut self, device: &str) -> String {
        self.tokens
            .entry(device.to_owned())
            .or_insert_with(fresh_token)
            .clone()
    }

    #[must_use]
    pub fn device_with_token(&self, token: &[u8]) -> Option<&str> {
        self.tokens
            .iter()
            .find(|(_, known)| decode(known).is_some_and(|known| same(&known, token)))
            .map(|(device, _)| device.as_str())
    }

    pub fn forget(&mut self, device: &str) {
        self.tokens.remove(device);
        self.owners.retain(|_, owner| owner != device);
        self.sound.remove(device);
    }
}

fn fresh_token() -> String {
    let mut bytes = [0u8; TOKEN_BYTES];
    getrandom::fill(&mut bytes).expect("the system has randomness");
    bytes
        .iter()
        .flat_map(|byte| {
            [
                HEX_DIGITS[usize::from(byte >> 4)],
                HEX_DIGITS[usize::from(byte & 0x0f)],
            ]
        })
        .map(char::from)
        .collect()
}

fn decode(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(text.get(at..at + 2)?, 16).ok())
        .collect()
}

fn same(left: &[u8], right: &[u8]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .fold(0u8, |differ, (a, b)| differ | (a ^ b))
            == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_made_once_per_device_and_found_by_its_bytes() {
        let mut saved = Saved::default();
        let token = saved.token("tab");
        assert_eq!(token.len(), TOKEN_BYTES * 2);
        assert_eq!(saved.token("tab"), token);
        assert_ne!(saved.token("phone"), token);
        let bytes = decode(&token).expect("hex");
        assert_eq!(saved.device_with_token(&bytes), Some("tab"));
        assert_eq!(saved.device_with_token(&bytes[1..]), None);
        assert_eq!(saved.device_with_token(&[0; TOKEN_BYTES]), None);
    }

    #[test]
    fn saving_and_loading_round_trips_and_forgetting_drops_both() {
        let dir = std::env::temp_dir().join(format!("mars-link-bt-state-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("bluetooth.json");
        let mut saved = Saved::default();
        saved.token("tab");
        saved
            .owners
            .insert("AA:AA:AA:AA:AA:01".into(), "tab".into());
        saved.sound.insert("tab".into());
        saved.save(&path).expect("saved");
        assert_eq!(Saved::load(&path), saved);
        saved.forget("tab");
        assert_eq!(saved, Saved::default());
        fs::remove_dir_all(&dir).ok();
        assert_eq!(Saved::load(&path), Saved::default());
    }
}
