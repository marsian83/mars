use std::fs;
use std::path::Path;

use anyhow::Context;

const PPM_MAGIC: &str = "P6";
const PPM_HEADER_FIELDS: usize = 4;
const BYTES_PER_PIXEL: usize = 3;

pub(crate) fn shows_something(ppm: &Path) -> anyhow::Result<bool> {
    let image = fs::read(ppm).with_context(|| format!("reading {}", ppm.display()))?;
    let pixels =
        ppm_pixels(&image).with_context(|| format!("{} isn't a PPM screendump", ppm.display()))?;
    let mut chunks = pixels.chunks_exact(BYTES_PER_PIXEL);
    let Some(first) = chunks.next() else {
        return Ok(false);
    };
    Ok(chunks.any(|pixel| pixel != first))
}

fn ppm_pixels(image: &[u8]) -> Option<&[u8]> {
    let mut fields = 0;
    let mut at = 0;
    while fields < PPM_HEADER_FIELDS {
        while image.get(at)?.is_ascii_whitespace() {
            at += 1;
        }
        let start = at;
        while !image.get(at)?.is_ascii_whitespace() {
            at += 1;
        }
        if fields == 0 && image.get(start..at)? != PPM_MAGIC.as_bytes() {
            return None;
        }
        fields += 1;
    }
    image.get(at + 1..)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_of_one_colour_shows_nothing() {
        let blank = [b"P6\n2 1\n255\n".as_slice(), &[0, 0, 0, 0, 0, 0]].concat();
        assert_eq!(ppm_pixels(&blank).unwrap().len(), 6);
        let drawn = [b"P6\n2 1\n255\n".as_slice(), &[0, 0, 0, 9, 9, 9]].concat();
        let dir = std::env::temp_dir().join(format!("mars-vmtest-screen-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("blank.ppm"), &blank).unwrap();
        fs::write(dir.join("drawn.ppm"), &drawn).unwrap();
        assert!(!shows_something(&dir.join("blank.ppm")).unwrap());
        assert!(shows_something(&dir.join("drawn.ppm")).unwrap());
        fs::remove_dir_all(dir).unwrap();
    }
}
