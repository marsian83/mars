use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::util::atomic_file::{self, Link};
use crate::util::xdg;

const FILE: &str = "mars/bluetooth-products.json";

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Remembered {
    by_address: BTreeMap<String, String>,
}

#[must_use]
pub(crate) fn default_file() -> PathBuf {
    xdg::state().join(FILE)
}

impl Remembered {
    #[must_use]
    pub(crate) fn read(file: &Path) -> Remembered {
        let text = match fs::read(file) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Remembered::default(),
            Err(error) => {
                log::warn!("bluetooth: reading {}: {error}", file.display());
                return Remembered::default();
            }
        };
        match serde_json::from_slice(&text) {
            Ok(by_address) => Remembered { by_address },
            Err(error) => {
                log::warn!(
                    "bluetooth: {} isn't a list of products: {error}",
                    file.display()
                );
                Remembered::default()
            }
        }
    }

    pub(crate) fn write(&self, file: &Path) -> std::io::Result<()> {
        let text = serde_json::to_vec_pretty(&self.by_address).map_err(std::io::Error::other)?;
        atomic_file::write_atomically(file, &text, Link::Replace)
    }

    #[must_use]
    pub(crate) fn art_folder(&self, address: &str) -> Option<&str> {
        self.by_address.get(address).map(String::as_str)
    }

    pub(crate) fn remember(&mut self, address: &str, art_folder: &str) -> bool {
        if self.art_folder(address) == Some(art_folder) {
            return false;
        }
        self.by_address
            .insert(address.to_string(), art_folder.to_string());
        true
    }

    pub(crate) fn forget(&mut self, address: &str) -> bool {
        self.by_address.remove(address).is_some()
    }
}
