use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Whose {
    AnApps,
    CoresOwnCapture,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Holder {
    pub pid: u32,
    pub program: String,
    pub device: PathBuf,
    pub whose: Whose,
}

fn open_files(process: &Path) -> Vec<PathBuf> {
    let Ok(descriptors) = fs::read_dir(process.join("fd")) else {
        return Vec::new();
    };
    descriptors
        .flatten()
        .filter_map(|descriptor| fs::read_link(descriptor.path()).ok())
        .collect()
}

#[must_use]
pub(super) fn holders(root: &Path, devices: &[PathBuf], own_captures: &[u32]) -> Vec<Holder> {
    let Ok(processes) = fs::read_dir(root.join("proc")) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for process in processes.flatten() {
        let Ok(pid) = process.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let folder = process.path();
        let files = open_files(&folder);
        for device in devices {
            if !files.contains(device) {
                continue;
            }
            let program = fs::read_to_string(folder.join("comm")).unwrap_or_default();
            found.push(Holder {
                pid,
                program: program.trim_end().to_string(),
                device: device.clone(),
                whose: if own_captures.contains(&pid) {
                    Whose::CoresOwnCapture
                } else {
                    Whose::AnApps
                },
            });
        }
    }
    found.sort_by_key(|holder| holder.pid);
    found
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::os::unix::fs::symlink;

    use super::*;

    fn add_process(root: &Path, pid: u32, program: &str, files: &[&str]) {
        let folder = root.join("proc").join(pid.to_string());
        fs::create_dir_all(folder.join("fd")).unwrap();
        fs::write(folder.join("comm"), format!("{program}\n")).unwrap();
        for (fd, file) in files.iter().enumerate() {
            symlink(file, folder.join("fd").join(fd.to_string())).unwrap();
        }
    }

    #[test]
    fn every_process_holding_a_camera_is_found_once_and_cores_own_are_marked() {
        let root = env::temp_dir().join(format!("mars-camera-users-{}", std::process::id()));
        fs::remove_dir_all(&root).ok();
        add_process(&root, 500, "zen", &["/dev/null"]);
        add_process(
            &root,
            510,
            "RDD Process",
            &["/dev/video3", "/dev/null", "/dev/video3"],
        );
        add_process(&root, 800, "obs", &["/dev/video3", "/dev/video12"]);
        add_process(&root, 850, "cheese", &["/dev/video40"]);
        add_process(&root, 900, "gst-launch-1.0", &["/dev/video3"]);
        let devices = [PathBuf::from("/dev/video3"), PathBuf::from("/dev/video12")];
        let found: Vec<(u32, &str, Whose)> = holders(&root, &devices, &[900])
            .iter()
            .map(|holder| {
                let device = devices.iter().position(|device| *device == holder.device);
                (
                    holder.pid,
                    ["video3", "video12"][device.unwrap()],
                    holder.whose,
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                (510, "video3", Whose::AnApps),
                (800, "video3", Whose::AnApps),
                (800, "video12", Whose::AnApps),
                (900, "video3", Whose::CoresOwnCapture),
            ]
        );
        fs::remove_dir_all(&root).unwrap();
    }
}
