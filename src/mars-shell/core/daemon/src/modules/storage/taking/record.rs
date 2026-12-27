use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::modules::storage::private_file;
use crate::util::fingerprint::ItemId;
use crate::util::wire_path;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct SetAside {
    #[serde(with = "wire_path::one")]
    pub(super) inside: PathBuf,
    #[serde(with = "wire_path::one")]
    name: PathBuf,
    #[serde(with = "wire_path::one")]
    aside: PathBuf,
    pub(super) item: ItemId,
}

impl SetAside {
    #[must_use]
    pub(super) fn new(inside: PathBuf, name: OsString, aside: OsString, item: ItemId) -> SetAside {
        SetAside {
            inside,
            name: name.into(),
            aside: aside.into(),
            item,
        }
    }

    #[must_use]
    pub(super) fn name(&self) -> &Path {
        &self.name
    }

    #[must_use]
    pub(super) fn aside(&self) -> &Path {
        &self.aside
    }

    #[must_use]
    pub(super) fn folder_aside(&self) -> PathBuf {
        self.inside.join(&self.aside)
    }
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Record {
    set_aside: Vec<SetAside>,
}

impl Record {
    #[must_use]
    pub(super) fn read(file: &Path) -> Vec<SetAside> {
        private_file::load::<Record>(file).set_aside
    }

    pub(super) fn write(file: &Path, set_aside: Vec<SetAside>) -> io::Result<()> {
        private_file::save(file, &Record { set_aside })
    }
}
