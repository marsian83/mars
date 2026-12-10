use std::env;
use std::path::Path;
use std::path::PathBuf;

use anyhow::Context;

pub(crate) struct Workspace {
    pub(crate) source: PathBuf,
    pub(crate) cache: PathBuf,
    pub(crate) out: PathBuf,
    pub(crate) sockets: PathBuf,
    iso: Option<PathBuf>,
}

impl Workspace {
    pub(crate) fn from_environment() -> anyhow::Result<Self> {
        Ok(Self {
            source: required("MARS_VMTEST_DIR")?,
            cache: required("MARS_VMTEST_CACHE")?,
            out: required("MARS_VMTEST_OUT")?,
            sockets: required("MARS_VMTEST_SOCKETS")?,
            iso: env::var_os("MARS_VMTEST_ISO")
                .filter(|iso| !iso.is_empty())
                .map(PathBuf::from),
        })
    }

    pub(crate) fn iso(&self) -> anyhow::Result<&Path> {
        self.iso.as_deref().context(
            "no ISO to test: MARS_VMTEST_ISO is empty and the builder's out folder has none",
        )
    }
}

fn required(name: &str) -> anyhow::Result<PathBuf> {
    env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .with_context(|| format!("{name} is not set (vmtest/run sets it)"))
}
