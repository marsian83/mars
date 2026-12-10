use std::mem;
use std::path::PathBuf;

use serde_json::{Value, json};

const FIELD: char = '\t';
pub(super) const FLAG_SET: &str = "1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CameraKind {
    Builtin,
    Usb,
    Link,
}

impl CameraKind {
    fn named(name: &str) -> Option<CameraKind> {
        Some(match name {
            "builtin" => CameraKind::Builtin,
            "usb" => CameraKind::Usb,
            "link" => CameraKind::Link,
            _ => return None,
        })
    }

    #[must_use]
    pub(super) fn as_str(self) -> &'static str {
        match self {
            CameraKind::Builtin => "builtin",
            CameraKind::Usb => "usb",
            CameraKind::Link => "link",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Engine {
    Intel,
    Libcamera,
    V4l2,
    Remote,
    Failed,
}

impl Engine {
    fn named(name: &str) -> Option<Engine> {
        Some(match name {
            "intel" => Engine::Intel,
            "libcamera" => Engine::Libcamera,
            "v4l2" => Engine::V4l2,
            "remote" => Engine::Remote,
            "failed" => Engine::Failed,
            _ => return None,
        })
    }

    #[must_use]
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Engine::Intel => "intel",
            Engine::Libcamera => "libcamera",
            Engine::V4l2 => "v4l2",
            Engine::Remote => "remote",
            Engine::Failed => "failed",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Framing {
    Off,
    On,
    Unavailable,
}

impl Framing {
    fn named(name: &str) -> Option<Framing> {
        Some(match name {
            "off" => Framing::Off,
            "on" => Framing::On,
            "unavailable" => Framing::Unavailable,
            _ => return None,
        })
    }

    fn as_str(self) -> &'static str {
        match self {
            Framing::Off => "off",
            Framing::On => "on",
            Framing::Unavailable => "unavailable",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CameraFacts {
    pub key: String,
    pub kind: CameraKind,
    pub name: String,
    pub device: PathBuf,
    pub live: bool,
    pub readers: u32,
    pub effects: bool,
    pub engine: Option<Engine>,
    pub framing: Framing,
    pub previewers: Option<Vec<u32>>,
}

impl CameraFacts {
    fn parsed(fields: &str) -> Option<CameraFacts> {
        let mut fields = fields.split(FIELD);
        let mut next = || fields.next();
        Some(CameraFacts {
            key: next()?.to_string(),
            kind: CameraKind::named(next()?)?,
            name: next()?.to_string(),
            device: PathBuf::from(next()?),
            live: next()? == FLAG_SET,
            readers: next()?.parse().ok()?,
            effects: next()? == FLAG_SET,
            engine: Engine::named(next()?),
            framing: next().and_then(Framing::named).unwrap_or(Framing::Off),
            previewers: next()
                .map(|pids| pids.split(',').filter_map(|pid| pid.parse().ok()).collect()),
        })
    }

    #[must_use]
    pub(super) fn streams(&self) -> usize {
        let readers = usize::try_from(self.readers).unwrap_or(usize::MAX);
        let previews = self.previewers.as_ref().map_or(0, Vec::len);
        readers.saturating_sub(previews)
    }

    #[must_use]
    pub(super) fn to_json(&self, apps: &[String]) -> Value {
        json!({
            "key": self.key,
            "kind": self.kind.as_str(),
            "name": self.name,
            "device": self.device,
            "live": self.live,
            "readers": self.readers,
            "effects": self.effects,
            "engine": self.engine.map(Engine::as_str),
            "framing": self.framing.as_str(),
            "apps": apps,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Snapshot {
    pub off: bool,
    pub selected: Option<String>,
    pub cameras: Vec<CameraFacts>,
}

impl Snapshot {
    #[must_use]
    pub(super) fn selected_camera(&self) -> Option<&CameraFacts> {
        self.camera(self.selected.as_deref()?)
    }

    #[must_use]
    pub(super) fn camera(&self, key: &str) -> Option<&CameraFacts> {
        self.cameras.iter().find(|camera| camera.key == key)
    }

    pub(super) fn read_cameras(&self) -> impl Iterator<Item = &CameraFacts> {
        let off = self.off;
        self.cameras
            .iter()
            .filter(move |camera| !off && camera.readers > 0)
    }

    #[must_use]
    pub(super) fn builtin(&self) -> Option<&CameraFacts> {
        self.cameras
            .iter()
            .find(|camera| camera.kind == CameraKind::Builtin)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Heard {
    Snapshot(Snapshot),
    Blocked(String),
    Gone,
}

#[derive(Debug, Default)]
pub(super) struct SnapshotReader {
    building: Snapshot,
}

impl SnapshotReader {
    pub(super) fn heard(&mut self, line: &str) -> Option<Heard> {
        let (word, rest) = line.split_once(FIELD).unwrap_or((line, ""));
        match word {
            "off" => {
                self.building = Snapshot {
                    off: rest == FLAG_SET,
                    ..Snapshot::default()
                };
            }
            "selected" => self.building.selected = Some(rest.to_string()),
            "camera" => self.building.cameras.extend(CameraFacts::parsed(rest)),
            "end" => return Some(Heard::Snapshot(mem::take(&mut self.building))),
            "notice" => {
                let key = rest.strip_prefix("blocked\t")?;
                return Some(Heard::Blocked(key.to_string()));
            }
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard_all(lines: &[&str]) -> Vec<Heard> {
        let mut reader = SnapshotReader::default();
        lines.iter().filter_map(|line| reader.heard(line)).collect()
    }

    #[test]
    fn a_snapshot_ends_at_end_and_notices_come_between() {
        let heard = heard_all(&[
            "off\t0",
            "camera\tacpi:OVTI02E1:00\tbuiltin\tBuilt-in Camera\t/dev/video9\t1\t2\t1\tintel\tunavailable",
            "camera\tusb:046d:0825@pci-0000:00:14.0-usb-0:1:1.0\tusb\tWebcam C270\t/dev/video10\t0\t0\t0\tfailed",
            "camera\tbroken\tsatellite\tX\t/dev/video11\t0\t0\t0\tnone",
            "end",
            "notice\tblocked\tacpi:OVTI02E1:00",
            "notice\ton",
            "off\t1",
            "end",
        ]);
        let [
            Heard::Snapshot(first),
            Heard::Blocked(key),
            Heard::Snapshot(second),
        ] = &heard[..]
        else {
            panic!("{heard:?}");
        };
        assert!(!first.off);
        assert_eq!(first.cameras.len(), 2);
        let builtin = &first.cameras[0];
        assert_eq!(builtin.kind, CameraKind::Builtin);
        assert_eq!(builtin.device, PathBuf::from("/dev/video9"));
        assert!(builtin.live && builtin.effects);
        assert_eq!(builtin.readers, 2);
        assert_eq!(builtin.engine, Some(Engine::Intel));
        assert_eq!(first.cameras[1].engine, Some(Engine::Failed));
        assert_eq!(builtin.framing, Framing::Unavailable);
        assert_eq!(first.cameras[1].framing, Framing::Off);
        assert_eq!(key, "acpi:OVTI02E1:00");
        assert!(second.off);
        assert!(second.cameras.is_empty());
    }

    #[test]
    fn the_selected_camera_is_the_one_the_service_names() {
        let heard = heard_all(&[
            "off\t0",
            "selected\tusb:a",
            "camera\tacpi:b\tbuiltin\tBuilt-in Camera\t/dev/video9\t0\t0\t1\tintel",
            "camera\tusb:a\tusb\tWebcam\t/dev/video10\t0\t0\t0\tnone",
            "end",
            "off\t0",
            "end",
        ]);
        let [Heard::Snapshot(two), Heard::Snapshot(none)] = &heard[..] else {
            panic!("{heard:?}");
        };
        let selected = two.selected_camera().map(|camera| camera.name.as_str());
        assert_eq!(selected, Some("Webcam"));
        assert_eq!(none.selected_camera(), None);
    }

    #[test]
    fn a_snapshot_cut_short_is_dropped_at_the_next_off_line() {
        let heard = heard_all(&[
            "off\t0",
            "selected\tacpi:b",
            "camera\tacpi:b\tbuiltin\tBuilt-in Camera\t/dev/video9\t0\t0\t1\tintel",
            "off\t1",
            "end",
        ]);
        let [Heard::Snapshot(only)] = &heard[..] else {
            panic!("{heard:?}");
        };
        assert!(only.off);
        assert!(only.cameras.is_empty());
        assert_eq!(only.selected, None);
    }
}
