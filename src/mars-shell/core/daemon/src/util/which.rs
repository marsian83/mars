use std::collections::HashSet;
use std::env;
use std::path::{Path, PathBuf};

use rustix::fs::Access;

const DEFAULT_PATH: &str = "/bin:/usr/bin";

#[must_use]
pub fn which(command: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH").map(|path| path.to_string_lossy().into_owned());
    which_in(command, path.as_deref())
}

#[must_use]
pub fn which_outside(command: &str, skipped_dir: &Path) -> Option<PathBuf> {
    let path = env::var("PATH").unwrap_or_else(|_| DEFAULT_PATH.to_string());
    which_in(command, Some(&path_without(&path, skipped_dir)))
}

fn path_without(path: &str, skipped_dir: &Path) -> String {
    let Ok(skipped_dir) = skipped_dir.canonicalize() else {
        return path.to_string();
    };
    let kept: Vec<&str> = path
        .split(':')
        .filter(|dir| Path::new(dir).canonicalize().ok().as_ref() != Some(&skipped_dir))
        .collect();
    kept.join(":")
}

fn which_in(command: &str, path: Option<&str>) -> Option<PathBuf> {
    let (dir, name) = if let Some(slash) = command.rfind('/') {
        (Some(&command[..slash.max(1)]), &command[slash + 1..])
    } else {
        (None, command)
    };
    let dirs: Vec<&str> = if let Some(dir) = dir {
        vec![dir]
    } else {
        let path = path.unwrap_or(DEFAULT_PATH);
        if path.is_empty() {
            return None;
        }
        path.split(':').collect()
    };
    let mut seen = HashSet::new();
    dirs.into_iter()
        .filter(|dir| seen.insert(*dir))
        .map(|dir| {
            if dir.is_empty() {
                PathBuf::from(name)
            } else {
                Path::new(dir).join(name)
            }
        })
        .find(|candidate| is_executable_file(candidate))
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
    fn a_skipped_folder_is_left_out_under_any_of_its_names() {
        let root = env::temp_dir().join(format!("mars-which-{}", process::id()));
        let (shims, real) = (root.join("shims"), root.join("real"));
        for dir in [&shims, &real] {
            fs::create_dir_all(dir).unwrap();
            let tool = dir.join("tool");
            fs::write(&tool, "#!/bin/sh\n").unwrap();
            fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let linked = root.join("linked");
        symlink(&shims, &linked).unwrap();
        let path = format!(
            "{}:{}:{}",
            linked.display(),
            shims.display(),
            real.display()
        );
        let kept = path_without(&path, &shims);
        assert_eq!(kept, real.display().to_string());
        assert_eq!(which_in("tool", Some(&kept)), Some(real.join("tool")));
        assert_eq!(path_without(&path, &root.join("missing")), path);
        fs::remove_dir_all(&root).unwrap();
    }
}
