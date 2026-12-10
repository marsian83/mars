use std::fs;
use std::path::Path;
use std::path::PathBuf;

use anyhow::Context;

const INSTALLED_DIR: &str = "installed";
const SMBIOS_PREFIX: &str = "io.systemd.credential:";
const CREDENTIALS: [(&str, &str); 6] = [
    (
        "systemd.extra-unit.mars-vmtest-check.service",
        "mars-vmtest-check.service",
    ),
    (
        "systemd.extra-unit.mars-vmtest-prompt.path",
        "mars-vmtest-prompt.path",
    ),
    (
        "systemd.extra-unit.mars-vmtest-prompt.service",
        "mars-vmtest-prompt.service",
    ),
    (
        "systemd.unit-dropin.sysinit.target~mars-vmtest",
        "sysinit.target.conf",
    ),
    (
        "systemd.unit-dropin.multi-user.target~mars-vmtest",
        "multi-user.target.conf",
    ),
    ("mars-vmtest.check", "check"),
];

pub(crate) fn installed_check_credentials(
    source: &Path,
    into: &Path,
) -> anyhow::Result<Vec<PathBuf>> {
    let files = source.join(INSTALLED_DIR);
    CREDENTIALS
        .iter()
        .enumerate()
        .map(|(index, (name, file))| {
            let path = files.join(file);
            let content =
                fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
            let credential = into.join(format!("credential-{index}"));
            fs::write(&credential, format!("{SMBIOS_PREFIX}{name}={content}"))?;
            Ok(credential)
        })
        .collect()
}
