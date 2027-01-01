use std::path::{Path, PathBuf};

pub(crate) const LONGEST_NAME_BYTES: usize = 255;
const LONGEST_EXTENSION_BYTES: usize = 16;

pub(crate) fn shortened(name: &str, longest: usize) -> String {
    if name.len() <= longest {
        return name.to_string();
    }
    let (stem, extension) = name
        .rfind('.')
        .filter(|at| name.len() - at <= LONGEST_EXTENSION_BYTES)
        .map_or((name, ""), |at| name.split_at(at));
    let kept = stem.floor_char_boundary(longest - extension.len());
    format!("{}{extension}", &stem[..kept])
}

pub(crate) struct Part {
    pub(crate) path: PathBuf,
    in_place: bool,
}

impl Part {
    pub(crate) fn of(file: &Path) -> Self {
        Self {
            path: file.with_added_extension("part"),
            in_place: false,
        }
    }

    pub(crate) fn put_in_place(mut self, file: &Path) -> std::io::Result<()> {
        std::fs::rename(&self.path, file)?;
        self.in_place = true;
        Ok(())
    }
}

pub(crate) fn write_whole(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let part = Part::of(file);
    std::fs::write(&part.path, bytes)?;
    part.put_in_place(file)
}

impl Drop for Part {
    fn drop(&mut self) {
        if !self.in_place {
            std::fs::remove_file(&self.path).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_is_itself_called_part_stays_once_it_is_in_place() {
        let dir = std::env::temp_dir().join(format!("mars-inbox-part-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("5_1.part");
        write_whole(&file, b"film").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"film");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_download_cut_off_leaves_no_part_file() {
        let file = std::env::temp_dir().join(format!("mars-inbox-cut-{}", std::process::id()));
        let part = Part::of(&file);
        let half = part.path.clone();
        std::fs::write(&half, "fi").unwrap();
        drop(part);
        assert!(!half.exists());
    }

    #[test]
    fn files_without_an_extension_have_part_files_of_their_own() {
        let part = |name: &str| Part::of(Path::new(name)).path.clone();
        assert_ne!(part("1700.000100-README"), part("1700.000200-README"));
    }
}
