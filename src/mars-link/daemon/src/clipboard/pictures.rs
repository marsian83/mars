use std::fs::File;
use std::io;
use std::io::Write;
use std::os::unix::fs::FileExt;

use mars_link_files::FileInfo;
use mars_link_files::Sinks;
use rustix::fs::MemfdFlags;

use super::wayland::IMAGE_PREFIX;
use super::wayland::LARGEST_PICTURE;

const MEMORY_FILE: &str = "mars-link-clipboard";

pub(crate) fn in_memory(bytes: &[u8]) -> io::Result<File> {
    let mut file = empty()?;
    file.write_all(bytes)?;
    Ok(file)
}

pub(crate) fn read_all(file: &File, size: u64) -> io::Result<Vec<u8>> {
    let length = usize::try_from(size).map_err(|_| io::ErrorKind::InvalidData)?;
    let mut bytes = vec![0; length];
    file.read_exact_at(&mut bytes, 0)?;
    Ok(bytes)
}

pub(crate) fn described(mime: &str, size: usize) -> FileInfo {
    let extension = mime
        .strip_prefix(IMAGE_PREFIX)
        .unwrap_or("bin")
        .replace(|character: char| !character.is_ascii_alphanumeric(), "");
    FileInfo {
        name: format!("clipboard.{extension}"),
        size: u64::try_from(size).unwrap_or(u64::MAX),
        mime: mime.to_owned(),
    }
}

pub(crate) fn takes(files: &[FileInfo]) -> Option<&FileInfo> {
    let [file] = files else {
        return None;
    };
    let fits = usize::try_from(file.size).is_ok_and(|size| size > 0 && size <= LARGEST_PICTURE);
    (fits && file.mime.starts_with(IMAGE_PREFIX)).then_some(file)
}

pub(crate) struct MemorySink(pub(crate) File);

impl MemorySink {
    pub(crate) fn new() -> io::Result<(Self, File)> {
        let file = empty()?;
        let kept = file.try_clone()?;
        Ok((Self(file), kept))
    }
}

impl Sinks for MemorySink {
    fn create(&mut self, _index: usize) -> io::Result<File> {
        self.0.try_clone()
    }

    fn keep(&mut self, _index: usize) -> io::Result<String> {
        Ok(String::new())
    }

    fn discard(&mut self, _index: usize) {}
}

fn empty() -> io::Result<File> {
    Ok(File::from(rustix::fs::memfd_create(
        MEMORY_FILE,
        MemfdFlags::CLOEXEC,
    )?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offered(mime: &str, size: u64) -> FileInfo {
        FileInfo {
            name: "clipboard".to_owned(),
            size,
            mime: mime.to_owned(),
        }
    }

    #[test]
    fn only_one_picture_of_a_sane_size_is_taken() {
        assert!(takes(&[offered("image/png", 10)]).is_some());
        assert!(takes(&[offered("image/png", 0)]).is_none());
        assert!(takes(&[offered("image/png", (16 << 20) + 1)]).is_none());
        assert!(takes(&[offered("text/plain", 10)]).is_none());
        assert!(takes(&[offered("image/png", 10), offered("image/png", 10)]).is_none());
    }

    #[test]
    fn a_picture_is_named_after_its_type() {
        assert_eq!(described("image/png", 3).name, "clipboard.png");
        assert_eq!(described("image/jpeg", 3).name, "clipboard.jpeg");
    }
}
