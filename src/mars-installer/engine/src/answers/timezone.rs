use std::fs::File;
use std::io::Read;
use std::path::Path;

const TZIF_MAGIC: &[u8; 4] = b"TZif";
const MAX_ZONE_BYTES: usize = 128;
const SHADOW_TREES: [&str; 2] = ["posix", "right"];

#[must_use]
pub(super) fn zone_exists(zoneinfo_dir: &Path, zone: &str) -> bool {
    if zone.len() > MAX_ZONE_BYTES {
        return false;
    }
    let mut components = zone.split('/').peekable();
    if components
        .peek()
        .is_some_and(|first| SHADOW_TREES.contains(first))
    {
        return false;
    }
    if !components.all(is_zone_component) {
        return false;
    }
    starts_with_tzif(&zoneinfo_dir.join(zone))
}

fn is_zone_component(component: &str) -> bool {
    !component.is_empty()
        && !component.starts_with('.')
        && component
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'+' | b'-'))
}

fn starts_with_tzif(path: &Path) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut magic = [0; 4];
    file.read_exact(&mut magic).is_ok() && &magic == TZIF_MAGIC
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn zoneinfo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for zone in [
            "Europe/Berlin",
            "America/Argentina/Buenos_Aires",
            "UTC",
            "posix/UTC",
        ] {
            let path = dir.path().join(zone);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"TZif2\0\0\0").unwrap();
        }
        fs::write(dir.path().join("zone1970.tab"), b"# not a zone").unwrap();
        dir
    }

    #[test]
    fn a_zone_exists_when_its_tzif_file_does() {
        let dir = zoneinfo();
        for zone in ["Europe/Berlin", "America/Argentina/Buenos_Aires", "UTC"] {
            assert!(zone_exists(dir.path(), zone), "{zone}");
        }
    }

    #[test]
    fn anything_else_is_not_a_zone() {
        let dir = zoneinfo();
        for zone in [
            "",
            "Europe",
            "Europe/Atlantis",
            "zone1970.tab",
            "posix/UTC",
            "../etc/passwd",
            "Europe/../UTC",
            "/UTC",
            "Europe//Berlin",
        ] {
            assert!(!zone_exists(dir.path(), zone), "{zone}");
        }
    }
}
