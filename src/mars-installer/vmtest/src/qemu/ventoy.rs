use std::fs;
use std::fs::File;
use std::io;
use std::io::Read;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::process::Stdio;

use anyhow::Context;
use sha2::Digest;
use sha2::Sha256;

use super::stick::StickRecipe;
use super::stick::stick_disk;
use crate::hex;

pub(crate) const DOWNLOAD_TOOL: &str = "curl";
const VERSION: &str = "1.1.19";
const RELEASE_SHA256: &str = "7eaa775fc5ecaef75ee81b5f0e98c976560db8e1d4032190ea8d70144da1e4a9";
const RELEASE_DIR: &str = "ventoy";
const STICK: &str = "ventoy";
const ISO_NAME: &str = "mars.iso";
const HASH_CHUNK: usize = 1024 * 1024;

pub(crate) fn release_name() -> String {
    format!("ventoy-{VERSION}-linux.tar.gz")
}

pub(crate) fn cached_release(cache: &Path) -> anyhow::Result<Option<PathBuf>> {
    let path = cache.join(RELEASE_DIR).join(release_name());
    if !path.exists() {
        return Ok(None);
    }
    if file_sha256(&path)? != RELEASE_SHA256 {
        fs::remove_file(&path).with_context(|| format!("removing {}", path.display()))?;
        return Ok(None);
    }
    Ok(Some(path))
}

pub(crate) fn download_release(cache: &Path) -> anyhow::Result<PathBuf> {
    let dir = cache.join(RELEASE_DIR);
    fs::create_dir_all(&dir).with_context(|| format!("making {}", dir.display()))?;
    let path = dir.join(release_name());
    let partial = path.with_extension("partial");
    let url = format!(
        "https://github.com/ventoy/Ventoy/releases/download/v{VERSION}/{}",
        release_name()
    );
    let output = Command::new(DOWNLOAD_TOOL)
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--output",
        ])
        .arg(&partial)
        .arg(&url)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .with_context(|| format!("running {DOWNLOAD_TOOL}"))?;
    if !output.status.success() {
        if partial.exists() {
            fs::remove_file(&partial).with_context(|| format!("removing {}", partial.display()))?;
        }
        anyhow::bail!(
            "downloading {url}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let found = file_sha256(&partial)?;
    if found != RELEASE_SHA256 {
        fs::remove_file(&partial).with_context(|| format!("removing {}", partial.display()))?;
        anyhow::bail!("{url} has sha256 {found}, not the pinned {RELEASE_SHA256}");
    }
    fs::rename(&partial, &path).with_context(|| format!("keeping {}", path.display()))?;
    Ok(path)
}

pub(crate) fn file_sha256(path: &Path) -> anyhow::Result<String> {
    let mut file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0; HASH_CHUNK];
    loop {
        match file.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => hasher.update(&chunk[..read]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error).with_context(|| format!("reading {}", path.display())),
        }
    }
    Ok(hex::encode(&hasher.finalize()))
}

pub(crate) fn ventoy_stick(iso_bytes: u64, iso_sha256: &str, release: Vec<u8>) -> StickRecipe {
    let disk = stick_disk(STICK, iso_bytes);
    let script = format!(
        r#"stick=${variable}
work=$(mktemp -d)
tar -xzf - -C "$work"
medium=$(findmnt -no SOURCE /run/archiso/bootmnt)
whole=$(lsblk -ndo PKNAME "$medium")
[ -z "$whole" ] || medium=/dev/$whole
printf 'y\ny\n' | sh "$work/ventoy-{VERSION}/Ventoy2Disk.sh" -I "$stick" >"$work/install.log" 2>&1 ||
    {{ cat "$work/install.log" >&2; exit 1; }}
udevadm settle
data=$(lsblk -lnpo PATH,PARTN "$stick" | awk '$2 == 1 {{ print $1 }}')
mnt=$(mktemp -d)
mount -t exfat "$data" "$mnt"
head -c {iso_bytes} "$medium" >"$mnt/{ISO_NAME}"
mkdir -p "$mnt/ventoy"
printf '%s\n' '{{"control":[{{"VTOY_DEFAULT_IMAGE":"/{ISO_NAME}"}},{{"VTOY_MENU_TIMEOUT":"1"}},{{"VTOY_SECONDARY_BOOT_MENU":"0"}}]}}' \
    >"$mnt/ventoy/ventoy.json"
sync
echo "{iso_sha256}  $mnt/{ISO_NAME}" | sha256sum --check --quiet -
umount "$mnt"
"#,
        variable = disk.variable(),
    );
    StickRecipe {
        name: STICK,
        disk,
        script,
        input: release,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_script_copies_the_iso_whole_and_checks_it() {
        let recipe = ventoy_stick(4096, "ab12", vec![1, 2]);
        let script = &recipe.script;
        assert!(script.starts_with("stick=$DISK_VENTOY\n"));
        assert!(script.contains("head -c 4096 "));
        assert!(script.contains("echo \"ab12  $mnt/mars.iso\" | sha256sum"));
        assert!(script.contains(r#"{"VTOY_DEFAULT_IMAGE":"/mars.iso"}"#));
        assert!(script.contains("ventoy-1.1.19/Ventoy2Disk.sh\" -I \"$stick\""));
        assert_eq!(recipe.name, "ventoy");
        assert_eq!(recipe.input, [1, 2]);
    }
}
