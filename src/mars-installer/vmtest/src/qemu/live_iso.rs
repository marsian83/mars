use std::fs;
use std::fs::File;
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::process::Stdio;
use std::time::UNIX_EPOCH;

use anyhow::Context;

use crate::hex;
use crate::workspace::Workspace;

const BOOT_ENTRY: &str = "boot/syslinux/archiso_sys-linux.cfg";
const ENTRY_LABEL: &str = "arch";
const GUEST_LAYER: &str = "guest";
const ENGINE_STAGE: &str = "engine-stage";
const ENGINE_DIR: &str = "usr/lib/mars-installer";
const ENGINE_NAME: &str = "mars-installd";
const LAYER_PREFIX: &str = "mars-iso/layer/";
const SERIAL_CONSOLE: [&str; 2] = ["console=ttyS0,115200", "console=tty0"];
const READY_MARK: &str = "ready";
const KEY_CHARACTERS: usize = 16;
const INITRD_ALIGNMENT: usize = 4;

pub(crate) struct LiveIso {
    pub(crate) iso: PathBuf,
    pub(crate) kernel: PathBuf,
    pub(crate) initrd: PathBuf,
    pub(crate) words: Vec<String>,
}

struct BootEntry {
    kernel: String,
    initrds: Vec<String>,
    words: Vec<String>,
}

impl LiveIso {
    pub(crate) fn prepare(workspace: &Workspace) -> anyhow::Result<Self> {
        let iso = workspace.iso()?.to_owned();
        let stage = workspace.cache.join(ENGINE_STAGE);
        stage_engine(workspace.installd()?, &stage)?;
        let layer = guest_layer(&workspace.source.join(GUEST_LAYER), &stage)?;
        let meta = fs::metadata(&iso).with_context(|| format!("reading {}", iso.display()))?;
        let key = hex::sha256(&[
            iso.as_os_str().as_encoded_bytes(),
            &meta.len().to_le_bytes(),
            &meta.mtime().to_le_bytes(),
            &layer,
        ]);
        let caches = workspace.cache.join("live");
        let dir = caches.join(&key[..KEY_CHARACTERS]);
        let entry = read_boot_entry(&iso)?;
        let live = Self {
            kernel: dir.join("kernel"),
            initrd: dir.join("initrd"),
            words: entry
                .words
                .iter()
                .cloned()
                .chain(SERIAL_CONSOLE.map(str::to_owned))
                .collect(),
            iso,
        };
        if !dir.join(READY_MARK).exists() {
            fs::create_dir_all(&dir)?;
            live.extract(&entry, &layer)?;
            File::create(dir.join(READY_MARK))?;
            remove_other_caches(&caches, &dir)?;
        }
        Ok(live)
    }

    fn extract(&self, entry: &BootEntry, layer: &[u8]) -> anyhow::Result<()> {
        fs::write(&self.kernel, iso_file(&self.iso, &entry.kernel)?)?;
        let mut initrd = Vec::new();
        for path in &entry.initrds {
            initrd.extend(iso_file(&self.iso, path)?);
        }
        initrd.resize(initrd.len().next_multiple_of(INITRD_ALIGNMENT), 0);
        initrd.extend_from_slice(layer);
        let mut file = File::create(&self.initrd)?;
        file.write_all(&initrd)?;
        Ok(())
    }
}

fn read_boot_entry(iso: &Path) -> anyhow::Result<BootEntry> {
    let text = String::from_utf8(iso_file(iso, BOOT_ENTRY)?)
        .with_context(|| format!("{BOOT_ENTRY} on the ISO isn't text"))?;
    parse_boot_entry(&text)
}

fn parse_boot_entry(text: &str) -> anyhow::Result<BootEntry> {
    let mut in_entry = false;
    let mut kernel = None;
    let mut initrds = Vec::new();
    let mut words = Vec::new();
    for line in text.lines() {
        let Some((key, value)) = line.trim().split_once(char::is_whitespace) else {
            continue;
        };
        let value = value.trim();
        let key = key.to_ascii_lowercase();
        if key == "label" {
            if in_entry {
                break;
            }
            in_entry = value == ENTRY_LABEL;
            continue;
        }
        if !in_entry {
            continue;
        }
        match key.as_str() {
            "linux" | "kernel" => kernel = Some(value.to_owned()),
            "initrd" => initrds.extend(value.split(',').map(|path| path.trim().to_owned())),
            "append" => words.extend(value.split_whitespace().map(str::to_owned)),
            _ => {}
        }
    }
    Ok(BootEntry {
        kernel: kernel.with_context(|| {
            format!("{BOOT_ENTRY} on the ISO has no LABEL {ENTRY_LABEL} with a kernel")
        })?,
        initrds,
        words,
    })
}

impl LiveIso {
    pub(crate) fn file(&self, path: &str) -> anyhow::Result<Vec<u8>> {
        iso_file(&self.iso, path)
    }
}

fn iso_file(iso: &Path, path: &str) -> anyhow::Result<Vec<u8>> {
    let inside = path.trim_start_matches('/');
    let output = Command::new("bsdtar")
        .arg("-xOf")
        .arg(iso)
        .arg(inside)
        .stderr(Stdio::piped())
        .output()
        .context("running bsdtar")?;
    if !output.status.success() || output.stdout.is_empty() {
        anyhow::bail!(
            "reading {inside} from {}: {}",
            iso.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(output.stdout)
}

fn stage_engine(installd: &Path, stage: &Path) -> anyhow::Result<()> {
    let dir = stage.join(ENGINE_DIR);
    fs::create_dir_all(&dir)?;
    let engine = dir.join(ENGINE_NAME);
    fs::copy(installd, &engine).with_context(|| {
        format!(
            "copying the test engine {} (MARS_VMTEST_INSTALLD)",
            installd.display()
        )
    })?;
    let mut path = engine.as_path();
    while path.starts_with(stage) && path != stage {
        File::open(path)?.set_modified(UNIX_EPOCH)?;
        path = path.parent().context("a staged path has a parent")?;
    }
    Ok(())
}

fn guest_layer(layer: &Path, stage: &Path) -> anyhow::Result<Vec<u8>> {
    let output = Command::new("bsdtar")
        .args([
            "--format", "newc", "--uid", "0", "--gid", "0", "--uname", "root", "--gname", "root",
        ])
        .args(["-s", &format!(",^,{LAYER_PREFIX},S")])
        .arg("-C")
        .arg(layer)
        .args(["-cf", "-", "etc", "usr"])
        .arg("-C")
        .arg(stage)
        .arg("usr")
        .stderr(Stdio::piped())
        .output()
        .context("running bsdtar")?;
    if !output.status.success() {
        anyhow::bail!(
            "packing the guest layer {}: {}",
            layer.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(output.stdout)
}

fn remove_other_caches(caches: &Path, keep: &Path) -> anyhow::Result<()> {
    for entry in fs::read_dir(caches)? {
        let path = entry?.path();
        if path != keep {
            fs::remove_dir_all(&path)
                .with_context(|| format!("removing the old live cache {}", path.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYSLINUX: &str = "\
LABEL arch
MENU LABEL Install Mars
LINUX /mars/boot/x86_64/vmlinuz-linux-zen
INITRD /mars/boot/x86_64/initramfs-linux-zen.img
APPEND archisobasedir=mars archisosearchuuid=2026 mars.verity=abc copytoram=n

LABEL mars_text
MENU LABEL Install Mars (text)
LINUX /mars/boot/x86_64/vmlinuz-linux-zen
APPEND archisobasedir=mars mars.installer=text
";

    #[test]
    fn the_first_syslinux_entry_gives_kernel_initrds_and_words() {
        let entry = parse_boot_entry(SYSLINUX).unwrap();
        assert_eq!(entry.kernel, "/mars/boot/x86_64/vmlinuz-linux-zen");
        assert_eq!(entry.initrds, ["/mars/boot/x86_64/initramfs-linux-zen.img"]);
        assert!(entry.words.iter().any(|word| word == "mars.verity=abc"));
        assert!(!entry.words.iter().any(|word| word == "mars.installer=text"));
    }

    #[test]
    fn a_config_without_the_entry_is_refused() {
        assert!(parse_boot_entry("LABEL other\nLINUX /x\n").is_err());
    }
}
