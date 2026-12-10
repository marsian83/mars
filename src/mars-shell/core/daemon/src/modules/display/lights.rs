use std::fs;
use std::path::Path;
use std::path::PathBuf;

use crate::util::sysfs;

const INTERNAL_CONNECTORS: [&str; 3] = ["-eDP-", "-LVDS-", "-DSI-"];
const KEYBOARD_LIGHT: &str = "kbd_backlight";
const TYPES_BEST_FIRST: [&str; 3] = ["firmware", "platform", "raw"];

struct Panel {
    connector: PathBuf,
    gpu: Option<PathBuf>,
}

#[must_use]
pub fn panel_backlight(root: &Path) -> Option<PathBuf> {
    let panels = connected_panels(root);
    by_name(&root.join("sys/class/backlight"))
        .into_iter()
        .min_by_key(|backlight| (type_rank(backlight), !drives_one_of(backlight, &panels)))
}

#[must_use]
pub fn keyboard_light(root: &Path) -> Option<PathBuf> {
    by_name(&root.join("sys/class/leds"))
        .into_iter()
        .find(|led| name_of(led).contains(KEYBOARD_LIGHT))
}

#[must_use]
pub fn name_of(device: &Path) -> String {
    device
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn by_name(class: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = fs::read_dir(class)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .collect();
    all.sort();
    all
}

fn connected_panels(root: &Path) -> Vec<Panel> {
    by_name(&root.join("sys/class/drm"))
        .into_iter()
        .filter(|connector| {
            let name = name_of(connector);
            INTERNAL_CONNECTORS.iter().any(|kind| name.contains(kind))
                && sysfs::text(&connector.join("status")).as_deref() == Some("connected")
        })
        .filter_map(|connector| {
            Some(Panel {
                gpu: fs::canonicalize(connector.join("device/device")).ok(),
                connector: fs::canonicalize(&connector).ok()?,
            })
        })
        .collect()
}

fn drives_one_of(backlight: &Path, panels: &[Panel]) -> bool {
    let Ok(parent) = fs::canonicalize(backlight.join("device")) else {
        return false;
    };
    panels
        .iter()
        .any(|panel| panel.connector == parent || panel.gpu.as_ref() == Some(&parent))
}

fn type_rank(backlight: &Path) -> usize {
    let kind = sysfs::text(&backlight.join("type"));
    TYPES_BEST_FIRST
        .iter()
        .position(|best| Some(*best) == kind.as_deref())
        .unwrap_or(TYPES_BEST_FIRST.len())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    fn machine(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("mars-lights-{}-{name}", std::process::id()));
        drop(fs::remove_dir_all(&root));
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn file(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn link(from: &Path, to: &Path) {
        fs::create_dir_all(from.parent().unwrap()).unwrap();
        fs::create_dir_all(to).unwrap();
        symlink(to, from).unwrap();
    }

    fn backlight(root: &Path, name: &str, kind: &str) -> PathBuf {
        let dev = root.join("sys/class/backlight").join(name);
        file(&dev.join("type"), kind);
        dev
    }

    fn panel(root: &Path, gpu: &str, connector: &str, status: &str) -> PathBuf {
        let node = root.join("sys/devices").join(gpu);
        let card = node.join("drm/card1");
        let dir = card.join(connector);
        file(&dir.join("status"), status);
        link(&card.join("device"), &node);
        link(&dir.join("device"), &card);
        link(&root.join("sys/class/drm").join(connector), &dir);
        dir
    }

    fn picked(root: &Path) -> Option<String> {
        let name = panel_backlight(root).map(|dev| name_of(&dev));
        fs::remove_dir_all(root).unwrap();
        name
    }

    #[test]
    fn of_two_raw_backlights_the_one_on_the_connected_panel_is_the_screens() {
        let root = machine("phantom");
        backlight(&root, "amdgpu_bl0", "raw\n");
        let real = backlight(&root, "amdgpu_bl1", "raw\n");
        let connector = panel(&root, "0000:04:00.0", "card1-eDP-1", "connected\n");
        link(&real.join("device"), &connector);
        assert_eq!(picked(&root).as_deref(), Some("amdgpu_bl1"));
    }

    #[test]
    fn a_backlight_on_the_gpu_counts_when_that_gpu_has_the_panel() {
        let root = machine("gpu-node");
        backlight(&root, "ddcci5", "raw\n");
        let on_gpu = backlight(&root, "nvidia_0", "raw\n");
        panel(&root, "0000:01:00.0", "card1-eDP-1", "connected\n");
        link(
            &on_gpu.join("device"),
            &root.join("sys/devices/0000:01:00.0"),
        );
        assert_eq!(picked(&root).as_deref(), Some("nvidia_0"));
    }

    #[test]
    fn the_firmwares_backlight_beats_a_raw_one_on_the_panel() {
        let root = machine("firmware");
        let raw = backlight(&root, "nvidia_0", "raw\n");
        backlight(&root, "nvidia_wmi_ec_backlight", "firmware\n");
        let connector = panel(&root, "0000:01:00.0", "card1-eDP-1", "connected\n");
        link(&raw.join("device"), &connector);
        assert_eq!(picked(&root).as_deref(), Some("nvidia_wmi_ec_backlight"));
    }

    #[test]
    fn a_panel_that_is_not_connected_does_not_break_the_tie() {
        let root = machine("unplugged");
        let phantom = backlight(&root, "amdgpu_bl1", "raw\n");
        backlight(&root, "amdgpu_bl0", "raw\n");
        let connector = panel(&root, "0000:04:00.0", "card1-eDP-1", "disconnected\n");
        link(&phantom.join("device"), &connector);
        assert_eq!(picked(&root).as_deref(), Some("amdgpu_bl0"));
    }

    #[test]
    fn without_a_panel_to_follow_the_kernels_order_of_types_decides() {
        let root = machine("types");
        backlight(&root, "aaa_raw", "raw\n");
        backlight(&root, "thinkpad_screen", "platform\n");
        assert_eq!(picked(&root).as_deref(), Some("thinkpad_screen"));
    }

    #[test]
    fn a_machine_without_lights_has_none() {
        let root = machine("none");
        assert_eq!(keyboard_light(&root), None);
        assert_eq!(picked(&root), None);
    }

    #[test]
    fn the_keyboard_light_is_found_under_each_drivers_name() {
        for name in [
            "tpacpi::kbd_backlight",
            "asus::kbd_backlight_1",
            "rgb:kbd_backlight",
            "samsung-galaxybook::kbd_backlight",
        ] {
            let root = machine("keyboard");
            for led in ["input2::capslock", "phy0-led", "platform::micmute", name] {
                file(
                    &root.join("sys/class/leds").join(led).join("brightness"),
                    "0\n",
                );
            }
            let found = keyboard_light(&root).map(|led| name_of(&led));
            fs::remove_dir_all(&root).unwrap();
            assert_eq!(found.as_deref(), Some(name));
        }
    }
}
