use std::path::Path;
use std::path::PathBuf;

use super::kernel_notified::KernelNotified;
use super::lights::keyboard_light;
use super::lights::panel_backlight;
use super::night_state::STATE_FILE;
use crate::util::inotify::Event;
use crate::util::inotify::Inotify;
use crate::util::inotify::Watch;

pub(super) struct Watches {
    pub(super) backlight: Option<PathBuf>,
    pub(super) backlight_changed: Option<KernelNotified>,
    pub(super) keyboard_changed: Option<KernelNotified>,
    pub(super) backlight_file_wds: Vec<i32>,
}

impl Watches {
    pub(super) fn open(root: &Path, ino: &Inotify) -> Watches {
        let backlight = panel_backlight(root);
        let backlight_changed = backlight
            .as_ref()
            .and_then(|dev| KernelNotified::open(&dev.join("actual_brightness")).ok());
        let keyboard_changed = keyboard_light(root)
            .and_then(|led| KernelNotified::open(&led.join("brightness_hw_changed")).ok());
        let backlight_file_wds = if backlight_changed.is_none() {
            backlight
                .iter()
                .filter_map(|dev| {
                    ino.add(&dev.join("brightness"), Watch::CLOSE_WRITE | Watch::MODIFY)
                        .ok()
                })
                .collect()
        } else {
            Vec::new()
        };
        Watches {
            backlight,
            backlight_changed,
            keyboard_changed,
            backlight_file_wds,
        }
    }

    pub(super) fn close(self, ino: &Inotify) {
        for wd in self.backlight_file_wds {
            ino.remove(wd);
        }
    }
}

pub(super) fn is_ours(events: &[Event], night_light_wd: Option<i32>, watches: &Watches) -> bool {
    events.iter().any(|e| {
        (Some(e.wd) == night_light_wd && e.name_text() == Some(STATE_FILE))
            || watches.backlight_file_wds.contains(&e.wd)
    })
}
