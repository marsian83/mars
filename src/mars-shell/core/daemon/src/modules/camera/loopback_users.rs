use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::util::desktop;

const OWN_PROGRAM_PREFIX: &str = "mars-camera";
const PARENT_FIELD: usize = 1;
const FIRST_USER_PID: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Holder {
    program: String,
    lineage: Vec<u32>,
    device: PathBuf,
}

fn parent(process: &Path) -> Option<u32> {
    let stat = fs::read_to_string(process.join("stat")).ok()?;
    let (_, after_name) = stat.rsplit_once(')')?;
    after_name
        .split_whitespace()
        .nth(PARENT_FIELD)?
        .parse()
        .ok()
}

fn lineage(proc: &Path, pid: u32) -> Vec<u32> {
    let mut lineage = vec![pid];
    let mut current = pid;
    while let Some(up) = parent(&proc.join(current.to_string())) {
        if up <= FIRST_USER_PID || lineage.contains(&up) {
            break;
        }
        lineage.push(up);
        current = up;
    }
    lineage
}

fn held_device(process: &Path, devices: &[PathBuf]) -> Option<PathBuf> {
    let descriptors = fs::read_dir(process.join("fd")).ok()?;
    descriptors
        .flatten()
        .filter_map(|descriptor| fs::read_link(descriptor.path()).ok())
        .find(|target| devices.contains(target))
}

#[must_use]
pub(super) fn holders(root: &Path, devices: &[PathBuf], own_captures: &[u32]) -> Vec<Holder> {
    let proc = root.join("proc");
    let Ok(processes) = fs::read_dir(&proc) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for process in processes.flatten() {
        let Ok(pid) = process.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        if own_captures.contains(&pid) {
            continue;
        }
        let folder = process.path();
        let Ok(program) = fs::read_to_string(folder.join("comm")) else {
            continue;
        };
        let program = program.trim_end().to_string();
        if program.starts_with(OWN_PROGRAM_PREFIX) {
            continue;
        }
        let Some(device) = held_device(&folder, devices) else {
            continue;
        };
        found.push(Holder {
            program,
            lineage: lineage(&proc, pid),
            device,
        });
    }
    found
}

fn window_with_pid(windows: &[Value], pid: u32) -> Option<&Value> {
    windows
        .iter()
        .find(|window| window.get("pid").and_then(Value::as_u64) == Some(u64::from(pid)))
}

fn app_name(window: &Value) -> Option<String> {
    let class = window
        .get("class")
        .and_then(Value::as_str)
        .filter(|class| !class.is_empty())?;
    let named = desktop::installed_apps().app_for(class);
    Some(named.map_or_else(|| class.to_string(), |app| app.display_name))
}

#[must_use]
pub(super) fn app_names(holders: &[Holder], windows: &[Value]) -> BTreeMap<PathBuf, Vec<String>> {
    let mut names: BTreeMap<PathBuf, Vec<String>> = BTreeMap::new();
    for holder in holders {
        let name = holder
            .lineage
            .iter()
            .find_map(|&pid| app_name(window_with_pid(windows, pid)?))
            .unwrap_or_else(|| holder.program.clone());
        let on_device = names.entry(holder.device.clone()).or_default();
        if !on_device.contains(&name) {
            on_device.push(name);
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::os::unix::fs::symlink;

    use serde_json::json;

    use super::*;

    fn fake_root() -> PathBuf {
        let root = env::temp_dir().join(format!("mars-camera-users-{}", std::process::id()));
        fs::remove_dir_all(&root).ok();
        root
    }

    fn add_process(root: &Path, pid: u32, parent: u32, program: &str, device: Option<&str>) {
        let folder = root.join("proc").join(pid.to_string());
        fs::create_dir_all(folder.join("fd")).unwrap();
        fs::write(folder.join("comm"), format!("{program}\n")).unwrap();
        let stat = format!("{pid} ({program}) S {parent} {pid} {pid} 0 -1 0 0 0 0 0 1 1");
        fs::write(folder.join("stat"), stat).unwrap();
        symlink("/dev/null", folder.join("fd/0")).unwrap();
        if let Some(device) = device {
            symlink(device, folder.join("fd/7")).unwrap();
        }
    }

    #[test]
    fn apps_are_named_by_their_window_else_by_program_per_camera_and_ours_are_left_out() {
        let root = fake_root();
        add_process(&root, 500, 1, "zen", None);
        add_process(&root, 510, 500, "RDD Process", Some("/dev/video3"));
        add_process(&root, 520, 500, "Isolated Web Co", Some("/dev/video3"));
        add_process(&root, 600, 1, "mars-camerad", Some("/dev/video3"));
        add_process(&root, 601, 600, "mars-camera-str", Some("/dev/video3"));
        add_process(&root, 700, 1, "ffmpeg", Some("/dev/video3"));
        add_process(&root, 800, 1, "obs", Some("/dev/video12"));
        add_process(&root, 850, 1, "cheese", Some("/dev/video40"));
        add_process(&root, 900, 1, "gst-launch-1.0", Some("/dev/video3"));
        let devices = [PathBuf::from("/dev/video3"), PathBuf::from("/dev/video12")];
        let mut found = holders(&root, &devices, &[900]);
        found.sort_by_key(|holder| holder.lineage[0]);
        let windows = [json!({"pid": 500, "class": "no-such-app-anywhere"})];
        let names = app_names(&found, &windows);
        assert_eq!(names[&devices[0]], ["no-such-app-anywhere", "ffmpeg"]);
        assert_eq!(names[&devices[1]], ["obs"]);
        assert_eq!(names.len(), 2);
        fs::remove_dir_all(&root).unwrap();
    }
}
