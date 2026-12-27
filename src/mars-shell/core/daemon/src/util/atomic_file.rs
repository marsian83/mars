use std::fs;
use std::io;
use std::io::{ErrorKind, Write};
use std::iter;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process;

const NEW_FILE_MODE: u32 = 0o644;
const CREATED_MODE: u32 = 0o600;
const PERMISSION_BITS: u32 = 0o777;
const TEMPORARY_SUFFIX_LENGTH: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    WriteTarget,
    Replace,
}

pub fn write_atomically(path: &Path, text: &[u8], link: Link) -> io::Result<()> {
    let written = match link {
        Link::WriteTarget => link_target(path)?,
        Link::Replace => path.to_path_buf(),
    };
    let folder = written
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "a written file has a folder"))?;
    fs::create_dir_all(folder)?;
    let mode = fs::metadata(&written).map_or(NEW_FILE_MODE, |metadata| {
        metadata.permissions().mode() & PERMISSION_BITS
    });
    let temporary = hidden_temporary_beside(&written);
    let placed = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(CREATED_MODE)
        .open(&temporary)
        .and_then(|mut file| {
            file.set_permissions(fs::Permissions::from_mode(mode))?;
            file.write_all(text)?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&temporary, &written));
    if let Err(error) = placed {
        if let Err(cleanup) = fs::remove_file(&temporary)
            && cleanup.kind() != ErrorKind::NotFound
        {
            log::warn!("{}: {cleanup}", temporary.display());
        }
        return Err(error);
    }
    if let Err(error) = fs::File::open(folder).and_then(|opened| opened.sync_all()) {
        log::warn!("{}: {error}", folder.display());
    }
    Ok(())
}

fn link_target(path: &Path) -> io::Result<PathBuf> {
    match fs::canonicalize(path) {
        Ok(target) => Ok(target),
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        Err(_) if fs::symlink_metadata(path).is_ok() => Err(io::Error::new(
            ErrorKind::NotFound,
            format!("{} is a broken link", path.display()),
        )),
        Err(_) => Ok(path.to_path_buf()),
    }
}

fn hidden_temporary_beside(target: &Path) -> PathBuf {
    let name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let suffix: String = iter::repeat_with(fastrand::alphanumeric)
        .take(TEMPORARY_SUFFIX_LENGTH)
        .collect();
    target.with_file_name(format!(".{name}.mars-{suffix}"))
}

fn through_links(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

pub fn written_if_changed(path: &Path, text: &str) -> io::Result<bool> {
    let path = through_links(path);
    if fs::read_to_string(&path).is_ok_and(|current| current == text) {
        return Ok(false);
    }
    let folder = path.parent().unwrap_or(Path::new("/"));
    fs::create_dir_all(folder)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let temporary = folder.join(format!(".{name}.{}.tmp", process::id()));
    let written = fs::File::create(&temporary).and_then(|mut file| {
        file.write_all(text.as_bytes())?;
        file.sync_all()
    });
    let renamed = written.and_then(|()| fs::rename(&temporary, &path));
    if renamed.is_err()
        && let Err(cleanup) = fs::remove_file(&temporary)
    {
        log::debug!("{}: {cleanup}", temporary.display());
    }
    renamed.map(|()| true)
}

pub fn placed(path: &Path, text: Option<&str>) -> io::Result<bool> {
    let Some(text) = text else {
        if fs::symlink_metadata(path).is_err() {
            return Ok(false);
        }
        super::remove_if_present(path)?;
        return Ok(true);
    };
    written_if_changed(path, text)
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::os::unix::fs::symlink;
    use std::process;

    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!("mars-atomic-{}-{name}", process::id()));
        fs::remove_dir_all(&dir).ok();
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_link_is_written_at_its_target_or_replaced_by_a_file_as_asked() {
        let dir = scratch("link");
        let target = dir.join("target");
        fs::write(&target, "old").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
        let link = dir.join("link");
        symlink(&target, &link).unwrap();

        write_atomically(&link, b"through", Link::WriteTarget).unwrap();
        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read_to_string(&target).unwrap(), "through");
        let mode = fs::metadata(&target).unwrap().permissions().mode() & PERMISSION_BITS;
        assert_eq!(mode, 0o600);

        write_atomically(&link, b"own", Link::Replace).unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().file_type().is_file());
        assert_eq!(fs::read_to_string(&link).unwrap(), "own");
        assert_eq!(fs::read_to_string(&target).unwrap(), "through");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2, "no temporary stays");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_new_file_gets_its_folder() {
        let dir = scratch("new");
        let file = dir.join("a/b/file");
        write_atomically(&file, b"x", Link::WriteTarget).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "x");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_rewrite_keeps_the_mode_past_the_umask_without_special_bits() {
        let dir = scratch("mode");
        let shared = dir.join("shared");
        fs::write(&shared, "old").unwrap();
        fs::set_permissions(&shared, fs::Permissions::from_mode(0o666)).unwrap();
        write_atomically(&shared, b"new", Link::Replace).unwrap();
        let mode = fs::metadata(&shared).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode, 0o666);

        let special = dir.join("special");
        fs::write(&special, "old").unwrap();
        fs::set_permissions(&special, fs::Permissions::from_mode(0o4755)).unwrap();
        write_atomically(&special, b"new", Link::Replace).unwrap();
        let mode = fs::metadata(&special).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode, 0o755);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_broken_link_says_so() {
        let dir = scratch("broken");
        let link = dir.join("link");
        symlink(dir.join("gone"), &link).unwrap();
        let error = write_atomically(&link, b"x", Link::WriteTarget).unwrap_err();
        assert!(error.to_string().contains("broken link"), "{error}");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_linked_file_is_written_where_the_link_points() {
        let folder = env::temp_dir().join(format!("mars-core-arrangement-files-{}", process::id()));
        fs::remove_dir_all(&folder).ok();
        fs::create_dir_all(folder.join("repo")).unwrap();
        fs::write(folder.join("repo/monitors.lua"), "old").unwrap();
        symlink("repo/monitors.lua", folder.join("monitors.lua")).unwrap();
        assert!(written_if_changed(&folder.join("monitors.lua"), "new").unwrap());
        assert!(!written_if_changed(&folder.join("monitors.lua"), "new").unwrap());
        assert!(
            fs::symlink_metadata(folder.join("monitors.lua"))
                .unwrap()
                .is_symlink()
        );
        assert_eq!(
            fs::read_to_string(folder.join("repo/monitors.lua")).unwrap(),
            "new"
        );
        fs::remove_dir_all(&folder).unwrap();
    }
}
