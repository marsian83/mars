use std::collections::HashSet;
use std::env;
use std::path::{Path, PathBuf};

use rustix::fs::Access;

const DEFAULT_PATH: &str = "/bin:/usr/bin";

#[must_use]
pub(crate) fn which(command: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH").map(|path| path.to_string_lossy().into_owned());
    which_in(command, path.as_deref())
}

#[must_use]
pub(crate) fn which_outside(command: &str, skipped_dirs: &[PathBuf]) -> Option<PathBuf> {
    let path = env::var("PATH").unwrap_or_else(|_| DEFAULT_PATH.to_string());
    first_outside(command, &path, skipped_dirs)
}

fn first_outside(command: &str, path: &str, skipped_dirs: &[PathBuf]) -> Option<PathBuf> {
    let skipped_files: HashSet<PathBuf> = skipped_dirs
        .iter()
        .filter_map(|dir| dir.join(command).canonicalize().ok())
        .collect();
    candidates(command, Some(path)).find(|candidate| {
        is_executable_file(candidate)
            && candidate
                .canonicalize()
                .is_ok_and(|file| !skipped_files.contains(&file))
    })
}

fn which_in(command: &str, path: Option<&str>) -> Option<PathBuf> {
    candidates(command, path).find(|candidate| is_executable_file(candidate))
}

fn candidates<'a>(command: &'a str, path: Option<&'a str>) -> impl Iterator<Item = PathBuf> + 'a {
    let (dir, name) = if let Some(slash) = command.rfind('/') {
        (Some(&command[..slash.max(1)]), &command[slash + 1..])
    } else {
        (None, command)
    };
    let dirs: Vec<&str> = match (dir, path.unwrap_or(DEFAULT_PATH)) {
        (Some(dir), _) => vec![dir],
        (None, "") => Vec::new(),
        (None, path) => path.split(':').collect(),
    };
    let mut seen = HashSet::new();
    dirs.into_iter()
        .filter(move |dir| seen.insert(*dir))
        .map(move |dir| {
            if dir.is_empty() {
                PathBuf::from(name)
            } else {
                Path::new(dir).join(name)
            }
        })
}

fn is_executable_file(path: &Path) -> bool {
    path.exists()
        && rustix::fs::access(path, Access::EXISTS | Access::EXEC_OK).is_ok()
        && !path.is_dir()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::process;

    use super::*;

    #[test]
    fn a_skipped_folders_file_is_left_out_under_any_of_its_names() {
        let root = env::temp_dir().join(format!("mars-which-{}", process::id()));
        let (shims, real, old) = (root.join("shims"), root.join("real"), root.join("old"));
        for dir in [&shims, &real, &old] {
            fs::create_dir_all(dir).unwrap();
        }
        for dir in [&shims, &real] {
            let tool = dir.join("tool");
            fs::write(&tool, "#!/bin/sh\n").unwrap();
            fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
        }
        symlink(shims.join("tool"), old.join("tool")).unwrap();
        let linked = root.join("linked");
        symlink(&shims, &linked).unwrap();
        let path = [&linked, &old, &shims, &real]
            .map(|dir| dir.display().to_string())
            .join(":");
        assert_eq!(
            first_outside("tool", &path, &[shims.clone()]),
            Some(real.join("tool"))
        );
        assert_eq!(
            first_outside("tool", &path, &[root.join("missing")]),
            Some(linked.join("tool"))
        );
        fs::remove_dir_all(&root).unwrap();
    }
}
