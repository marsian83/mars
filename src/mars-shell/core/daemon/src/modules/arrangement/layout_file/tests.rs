use super::*;
use crate::modules::arrangement::device_places::{Anchor, Beside, DevicePlace, Side};
use crate::modules::arrangement::output::{Mode, Resolution};

fn panel() -> Screen {
    Screen {
        connector: "eDP-1".into(),
        use_as: Use::Main,
        at: Point::default(),
        scale: 1.6,
        mode: Mode {
            resolution: Resolution {
                width: 2880,
                height: 1800,
            },
            rate: 120.0,
        },
        rotation: Rotation::Upright,
        smooth: true,
        colour: Colour::Vivid,
        depth: Depth::Ten,
        hdr: false,
        profile: None,
        workspaces: Workspaces::Any,
    }
}

#[test]
fn a_written_file_reads_back_the_same() {
    let set = SetKey("Samsung Display Corp. 0x4189".into());
    let mut remembered = Remembered::default();
    remembered.choices.lid = Lid::Sleep;
    let mut layout = Layout::default();
    layout
        .screens
        .insert(ScreenId("Samsung Display Corp. 0x4189".into()), panel());
    let mut monitor = panel();
    monitor.connector = "DP-1".into();
    monitor.use_as = Use::Mirror;
    monitor.profile = Some(PathBuf::from("/home/someone/dell.icc"));
    remembered.keep(&set, &layout);
    remembered.waiting.insert("DP-1".into(), monitor);
    for (key, side) in [("tablet-key", Side::Right), ("phone-key", Side::Left)] {
        let beside = if side == Side::Right {
            Beside::Screen(ScreenId("Samsung Display Corp. 0x4189".into()))
        } else {
            Beside::Device(DeviceKey("tablet-key".into()))
        };
        let place = DevicePlace {
            name: "A tablet".into(),
            anchor: Anchor {
                beside,
                side,
                along: -275,
            },
            pointer: side == Side::Right,
        };
        remembered.devices.put_last(DeviceKey(key.into()), place);
    }
    let text = text_of(&remembered);
    assert_eq!(parsed(&text).unwrap(), remembered, "{text}");
    assert!(
        text.starts_with("latest = \"Samsung Display Corp. 0x4189\"\n"),
        "{text}"
    );
    assert!(text.contains("\n[choices]\nlid = \"sleep\"\n"), "{text}");
    assert!(
            text.contains("[devices.tablet-key]\nname = \"A tablet\"\nbeside = \"Samsung Display Corp. 0x4189\"\nside = \"right\"\nalong = -275\npointer = true\n\n[devices.phone-key]"),
            "{text}"
        );
    assert!(
            text.contains("[devices.phone-key]\nname = \"A tablet\"\nbeside_device = \"tablet-key\"\nside = \"left\""),
            "{text}"
        );
    assert!(
            text.contains("[layouts.\"Samsung Display Corp. 0x4189\".\"Samsung Display Corp. 0x4189\"]\nconnector = \"eDP-1\"\nuse = \"main\"\n"),
            "{text}"
        );
}

#[test]
fn with_remember_off_only_the_latest_layout_is_kept() {
    let mut remembered = Remembered::default();
    let alone = SetKey("panel".into());
    let docked = SetKey("panel + monitor".into());
    remembered.keep(&alone, &Layout::default());
    remembered.keep(&docked, &Layout::default());
    assert!(remembered.remembered(&alone).is_some());
    remembered.choices.remember = false;
    assert!(remembered.remembered(&alone).is_none());
    remembered.keep(&alone, &Layout::default());
    assert_eq!(remembered.layouts.len(), 1);
    assert!(remembered.remembered(&alone).is_some());
}

#[test]
fn choices_change_one_key_at_a_time_and_refuse_nonsense() {
    let choices = Choices::default()
        .chosen(&json!({"new_screen": "mirror", "remember": false}))
        .unwrap();
    assert_eq!(choices.new_screen, NewScreen::Mirror);
    assert!(!choices.remember);
    assert_eq!(choices.lid, Lid::Keep);
    for wrong in [
        json!({}),
        json!({"lid": "open"}),
        json!({"remember": "yes"}),
    ] {
        assert!(Choices::default().chosen(&wrong).is_err(), "{wrong}");
    }
}
