use std::fs;
use std::fs::File;
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::process::Stdio;

use anyhow::Context;

use crate::hex;
use crate::workspace::Workspace;

const BOOT_ENTRY: &str = "loader/entries/01-archiso-linux.conf";
const GUEST_LAYER: &str = "guest";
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
        let layer = guest_layer(&workspace.source.join(GUEST_LAYER))?;
        let meta = fs::metadata(&iso).with_context(|| format!("reading {}", iso.display()))?;
        let key = hex::sha256(&[
            iso.as_os_str().as_encoded_bytes(),
            &meta.len().to_le_bytes(),
            &meta.mtime().to_le_bytes(),
            &layer,
        ]);
        let dir = workspace.cache.join("live").join(&key[..KEY_CHARACTERS]);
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
    let mut kernel = None;
    let mut initrds = Vec::new();
    let mut words = Vec::new();
    for line in text.lines() {
        let Some((key, value)) = line.trim().split_once(char::is_whitespace) else {
            continue;
        };
        let value = value.trim();
        match key {
            "linux" => kernel = Some(value.to_owned()),
            "initrd" => initrds.push(value.to_owned()),
            "options" => words.extend(value.split_whitespace().map(str::to_owned)),
            _ => {}
        }
    }
    Ok(BootEntry {
        kernel: kernel.with_context(|| format!("{BOOT_ENTRY} on the ISO names no kernel"))?,
        initrds,
        words,
    })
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

fn guest_layer(layer: &Path) -> anyhow::Result<Vec<u8>> {
    let output = Command::new("bsdtar")
        .args([
            "--format", "newc", "--uid", "0", "--gid", "0", "--uname", "root", "--gname", "root",
        ])
        .args(["-s", &format!(",^,{LAYER_PREFIX},S")])
        .arg("-C")
        .arg(layer)
        .args(["-cf", "-", "etc", "usr"])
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
