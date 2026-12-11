use std::fs;
use std::fs::File;
use std::io::Write;
use std::ops::Range;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::process::Stdio;
use std::time::UNIX_EPOCH;

use anyhow::Context;

use crate::hex;
use crate::workspace::Workspace;

pub(crate) const BOOT_IMAGE: &str = "mars/boot/x86_64/mars-live.efi";
const COMMAND_LINE: &str = "cmdline";
const CACHE_FORMAT: &[u8] = b"boot-image-on-iso9660";
const GUEST_LAYER: &str = "guest";
const ENGINE_STAGE: &str = "engine-stage";
const ENGINE_DIR: &str = "usr/lib/mars-installer";
const ENGINE_NAME: &str = "mars-installd";
const LAYER_ROOT: &str = "mars-iso";
const LAYER: &str = "layer";
const LAYER_TOPS: [&str; 2] = ["etc", "usr"];
const SERIAL_CONSOLE: [&str; 2] = ["console=ttyS0,115200", "console=tty0"];
const READY_MARK: &str = "ready";
const KEY_CHARACTERS: usize = 16;
const INITRD_ALIGNMENT: usize = 4;
const PE_HEADER_POINTER: usize = 0x3c;
const PE_SIGNATURE: &[u8] = b"PE\0\0";
const PE_SECTION_COUNT: usize = 6;
const PE_OPTIONAL_HEADER_SIZE: usize = 20;
const PE_HEADERS: usize = 24;
const PE_SECTION_ENTRY: usize = 40;
const PE_SECTION_NAME: usize = 8;
const PE_VIRTUAL_SIZE: usize = 8;
const PE_RAW_SIZE: usize = 16;
const PE_RAW_START: usize = 20;
const KERNEL_SECTION: &str = ".linux";
const INITRD_SECTION: &str = ".initrd";
const COMMAND_LINE_SECTION: &str = ".cmdline";

pub(crate) struct LiveIso {
    pub(crate) iso: PathBuf,
    pub(crate) kernel: PathBuf,
    pub(crate) initrd: PathBuf,
    pub(crate) words: Vec<String>,
}

struct BootImage<'image> {
    kernel: &'image [u8],
    initrd: &'image [u8],
    command_line: String,
}

impl LiveIso {
    pub(crate) fn prepare(workspace: &Workspace) -> anyhow::Result<Self> {
        let iso = workspace.iso()?.to_owned();
        let stage = workspace.cache.join(ENGINE_STAGE);
        stage_engine(workspace.installd()?, &stage)?;
        let layer = guest_layer(&workspace.source.join(GUEST_LAYER), &stage)?;
        let meta = fs::metadata(&iso).with_context(|| format!("reading {}", iso.display()))?;
        let key = hex::sha256(&[
            CACHE_FORMAT,
            iso.as_os_str().as_encoded_bytes(),
            &meta.len().to_le_bytes(),
            &meta.mtime().to_le_bytes(),
            &layer,
        ]);
        let caches = workspace.cache.join("live");
        let dir = caches.join(&key[..KEY_CHARACTERS]);
        let mut live = Self {
            kernel: dir.join("kernel"),
            initrd: dir.join("initrd"),
            words: Vec::new(),
            iso,
        };
        if !dir.join(READY_MARK).exists() {
            fs::create_dir_all(&dir)?;
            live.extract(&dir, &layer)?;
            File::create(dir.join(READY_MARK))?;
            remove_other_caches(&caches, &dir)?;
        }
        let command_line = fs::read_to_string(dir.join(COMMAND_LINE))
            .with_context(|| format!("reading the live cache's {COMMAND_LINE}"))?;
        live.words = command_line
            .split_whitespace()
            .map(str::to_owned)
            .chain(SERIAL_CONSOLE.map(str::to_owned))
            .collect();
        Ok(live)
    }

    fn extract(&self, dir: &Path, layer: &[u8]) -> anyhow::Result<()> {
        let image = self.iso_file(BOOT_IMAGE)?;
        let boot = read_boot_image(&image)?;
        fs::write(&self.kernel, boot.kernel)?;
        let mut initrd = boot.initrd.to_vec();
        initrd.resize(initrd.len().next_multiple_of(INITRD_ALIGNMENT), 0);
        initrd.extend_from_slice(layer);
        let mut file = File::create(&self.initrd)?;
        file.write_all(&initrd)?;
        fs::write(dir.join(COMMAND_LINE), boot.command_line)?;
        Ok(())
    }

    pub(crate) fn iso_file(&self, path: &str) -> anyhow::Result<Vec<u8>> {
        let output = Command::new("bsdtar")
            .arg("-xOf")
            .arg(&self.iso)
            .arg(path)
            .stderr(Stdio::piped())
            .output()
            .context("running bsdtar")?;
        if !output.status.success() || output.stdout.is_empty() {
            anyhow::bail!(
                "reading {path} from the ISO 9660 side of {}: {}",
                self.iso.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        Ok(output.stdout)
    }
}

pub(crate) fn command_line_start(image: &[u8]) -> anyhow::Result<usize> {
    Ok(section_range(image, COMMAND_LINE_SECTION)?.start)
}

fn read_boot_image(image: &[u8]) -> anyhow::Result<BootImage<'_>> {
    let command_line = section(image, COMMAND_LINE_SECTION)?;
    let command_line = String::from_utf8(command_line.to_vec())
        .context("the boot image's command line isn't text")?;
    Ok(BootImage {
        kernel: section(image, KERNEL_SECTION)?,
        initrd: section(image, INITRD_SECTION)?,
        command_line: command_line.trim_end_matches('\0').trim().to_owned(),
    })
}

fn section<'image>(image: &'image [u8], name: &str) -> anyhow::Result<&'image [u8]> {
    let range = section_range(image, name)?;
    image
        .get(range)
        .with_context(|| format!("the boot image's {name} section runs past its end"))
}

fn section_range(image: &[u8], name: &str) -> anyhow::Result<Range<usize>> {
    let header = read_u32(image, PE_HEADER_POINTER)
        .and_then(|pointer| usize::try_from(pointer).ok())
        .context("the boot image is too short for a PE file")?;
    if image.get(header..header + PE_SIGNATURE.len()) != Some(PE_SIGNATURE) {
        anyhow::bail!("the boot image is not a PE file");
    }
    let count = read_u16(image, header + PE_SECTION_COUNT)
        .context("the boot image's header is cut short")?;
    let optional = read_u16(image, header + PE_OPTIONAL_HEADER_SIZE)
        .context("the boot image's header is cut short")?;
    let table = header + PE_HEADERS + usize::from(optional);
    for index in 0..usize::from(count) {
        let entry = table + index * PE_SECTION_ENTRY;
        let raw_name = image
            .get(entry..entry + PE_SECTION_NAME)
            .context("the boot image's section table is cut short")?;
        let end = raw_name
            .iter()
            .position(|&byte| byte == 0)
            .unwrap_or(PE_SECTION_NAME);
        if raw_name.get(..end) != Some(name.as_bytes()) {
            continue;
        }
        let field = |offset| {
            read_u32(image, entry + offset)
                .and_then(|value| usize::try_from(value).ok())
                .context("the boot image's section table is cut short")
        };
        let raw_size = field(PE_RAW_SIZE)?;
        let virtual_size = field(PE_VIRTUAL_SIZE)?;
        let length = if virtual_size == 0 {
            raw_size
        } else {
            virtual_size.min(raw_size)
        };
        let start = field(PE_RAW_START)?;
        if start + length > image.len() {
            anyhow::bail!("the boot image's {name} section runs past its end");
        }
        return Ok(start..start + length);
    }
    anyhow::bail!("the boot image has no {name} section")
}

fn read_u16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn read_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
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
    pin_times(&engine, stage)?;
    let layer_dir = stage.join(LAYER_ROOT).join(LAYER);
    fs::create_dir_all(&layer_dir)?;
    pin_times(&layer_dir, stage)
}

fn pin_times(staged: &Path, stage: &Path) -> anyhow::Result<()> {
    let mut path = staged;
    while path.starts_with(stage) && path != stage {
        File::open(path)?.set_modified(UNIX_EPOCH)?;
        path = path.parent().context("a staged path has a parent")?;
    }
    Ok(())
}

fn guest_layer(layer: &Path, stage: &Path) -> anyhow::Result<Vec<u8>> {
    let mut command = Command::new("bsdtar");
    command.args([
        "--format", "newc", "--uid", "0", "--gid", "0", "--uname", "root", "--gname", "root",
    ]);
    for top in LAYER_TOPS {
        command.args(["-s", &format!(",^{top},{LAYER_ROOT}/{LAYER}/{top},S")]);
    }
    let output = command
        .arg("-C")
        .arg(stage)
        .args(["-cf", "-", LAYER_ROOT])
        .arg("-C")
        .arg(layer)
        .args(LAYER_TOPS)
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

    fn pe_with(sections: &[(&str, &[u8], usize)]) -> Vec<u8> {
        let header = 0x80;
        let table = header + PE_HEADERS;
        let mut image = vec![0; table + sections.len() * PE_SECTION_ENTRY];
        image[PE_HEADER_POINTER..PE_HEADER_POINTER + 4]
            .copy_from_slice(&u32::try_from(header).unwrap_or_default().to_le_bytes());
        image[header..header + 4].copy_from_slice(PE_SIGNATURE);
        image[header + PE_SECTION_COUNT..header + PE_SECTION_COUNT + 2].copy_from_slice(
            &u16::try_from(sections.len())
                .unwrap_or_default()
                .to_le_bytes(),
        );
        for (index, (name, data, padding)) in sections.iter().enumerate() {
            let entry = table + index * PE_SECTION_ENTRY;
            let start = image.len();
            image.extend_from_slice(data);
            image.resize(image.len() + padding, 0);
            let put = |image: &mut Vec<u8>, offset: usize, value: usize| {
                image[entry + offset..entry + offset + 4]
                    .copy_from_slice(&u32::try_from(value).unwrap_or_default().to_le_bytes());
            };
            image[entry..entry + name.len()].copy_from_slice(name.as_bytes());
            put(&mut image, PE_VIRTUAL_SIZE, data.len());
            put(&mut image, PE_RAW_SIZE, data.len() + padding);
            put(&mut image, PE_RAW_START, start);
        }
        image
    }

    #[test]
    fn the_boot_image_gives_kernel_initrd_and_words() {
        let image = pe_with(&[
            (".osrel", &b"ID=mars"[..], 0),
            (
                ".cmdline",
                &b"archisobasedir=mars mars.verity=abc lockdown=integrity\0"[..],
                7,
            ),
            (".linux", &b"kernel"[..], 10),
            (".initrd", &b"initrd"[..], 2),
        ]);
        let boot = read_boot_image(&image).unwrap_or_else(|error| panic!("{error:#}"));
        assert_eq!(boot.kernel, b"kernel");
        assert_eq!(boot.initrd, b"initrd");
        assert_eq!(
            boot.command_line,
            "archisobasedir=mars mars.verity=abc lockdown=integrity"
        );
    }

    #[test]
    fn a_boot_image_without_a_kernel_is_refused() {
        let image = pe_with(&[
            (".cmdline", &b"quiet"[..], 0),
            (".initrd", &b"initrd"[..], 0),
        ]);
        assert!(read_boot_image(&image).is_err());
        assert!(read_boot_image(b"not a PE file").is_err());
    }

    #[test]
    fn the_command_line_is_found_where_its_bytes_are() {
        let image = pe_with(&[
            (".linux", &b"kernel"[..], 3),
            (".cmdline", &b"mars.verity=abc\0"[..], 0),
        ]);
        let start = command_line_start(&image).unwrap_or_else(|error| panic!("{error:#}"));
        assert_eq!(image.get(start..start + 11), Some(&b"mars.verity"[..]));
        assert!(command_line_start(&pe_with(&[(".linux", &b"kernel"[..], 0)])).is_err());
    }
}
