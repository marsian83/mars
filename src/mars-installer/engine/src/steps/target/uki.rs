use object::LittleEndian;
use object::pe::IMAGE_DIRECTORY_ENTRY_SECURITY;
use object::read::pe::PeFile64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Uki<'image> {
    pub initrd: &'image [u8],
    pub cmdline: String,
    pub os_release: String,
    pub kernel_version: String,
    pub carries_signature: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UkiFault {
    #[error("not a 64-bit PE image")]
    NotPe,
    #[error("its {0} section is missing or empty")]
    MissingSection(&'static str),
    #[error("its {0} section is not text")]
    NotText(&'static str),
}

const LINUX: &str = ".linux";
const INITRD: &str = ".initrd";
const CMDLINE: &str = ".cmdline";
const OSREL: &str = ".osrel";
const UNAME: &str = ".uname";

pub fn read_uki(image: &[u8]) -> Result<Uki<'_>, UkiFault> {
    let pe = PeFile64::parse(image).map_err(|_| UkiFault::NotPe)?;
    section(&pe, LINUX)?;
    let carries_signature = pe
        .data_directory(IMAGE_DIRECTORY_ENTRY_SECURITY)
        .is_some_and(|directory| directory.size.get(LittleEndian) > 0);
    Ok(Uki {
        initrd: section(&pe, INITRD)?,
        cmdline: text_section(&pe, CMDLINE)?,
        os_release: text_section(&pe, OSREL)?,
        kernel_version: text_section(&pe, UNAME)?,
        carries_signature,
    })
}

#[must_use]
pub fn os_release_id(os_release: &str) -> Option<&str> {
    os_release.lines().find_map(|line| {
        let value = line.strip_prefix("ID=")?;
        Some(value.trim_matches('"'))
    })
}

fn section<'image>(pe: &PeFile64<'image>, name: &'static str) -> Result<&'image [u8], UkiFault> {
    use object::Object;
    use object::ObjectSection;

    let data = pe
        .section_by_name(name)
        .and_then(|found| found.data().ok())
        .unwrap_or_default();
    if data.iter().all(|byte| *byte == 0) {
        Err(UkiFault::MissingSection(name))
    } else {
        Ok(data)
    }
}

fn text_section(pe: &PeFile64<'_>, name: &'static str) -> Result<String, UkiFault> {
    let data = section(pe, name)?;
    let text = std::str::from_utf8(data).map_err(|_| UkiFault::NotText(name))?;
    Ok(text.trim_end_matches('\0').trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn junk_is_not_a_boot_image() {
        assert_eq!(read_uki(b"MZ not really"), Err(UkiFault::NotPe));
        assert_eq!(read_uki(&[]), Err(UkiFault::NotPe));
    }

    #[test]
    fn reads_the_id_of_os_release() {
        assert_eq!(os_release_id("NAME=\"Mars\"\nID=mars\n"), Some("mars"));
        assert_eq!(os_release_id("ID=\"mars\"\n"), Some("mars"));
        assert_eq!(os_release_id("ID_LIKE=arch\n"), None);
    }
}
