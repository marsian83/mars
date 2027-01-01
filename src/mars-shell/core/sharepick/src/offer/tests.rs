use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;

use super::{Offer, Window, screens, windows};

#[test]
fn windows_come_with_their_hyprland_address() {
    let list = "412[HC>]zen[HT>]Meet - vtk[HE>]94299912718848[HA>]\
                9[HC>]com.mitchellh.ghostty[HT>]~/dev[HE>]94299912800000[HA>]";
    assert_eq!(
        windows(list),
        vec![
            Window {
                handle: 412,
                class: "zen".into(),
                address: 94_299_912_718_848,
            },
            Window {
                handle: 9,
                class: "com.mitchellh.ghostty".into(),
                address: 94_299_912_800_000,
            },
        ]
    );
}

#[test]
fn a_title_may_hold_the_other_marks_letters() {
    let list = "1[HC>]a[HT>]b: [HC> c[HE>]7[HA>]";
    assert_eq!(windows(list)[0].address, 7);
}

#[test]
fn a_title_that_is_not_utf8_keeps_every_window() {
    let list =
        OsStr::from_bytes(b"1[HC>]xterm[HT>]Caf\xe9[HE>]7[HA>]2[HC>]zen[HT>]Meet[HE>]8[HA>]");
    let offer = Offer::of(list, OsStr::new(""));
    let addresses: Vec<u64> = offer.windows.iter().map(|window| window.address).collect();
    assert_eq!(addresses, [7, 8]);
}

#[test]
fn a_broken_window_entry_is_left_out() {
    assert!(windows("x[HC>]a[HT>]b[HE>]1[HA>]").is_empty());
    assert!(windows("1[HC>]a[HE>]1[HA>]").is_empty());
    assert!(windows("").is_empty());
}

#[test]
fn screens_are_read_by_their_length() {
    assert_eq!(
        screens("5:eDP-1:0:0:1800:1125;6:DP-2;x:1800:0:2560:1440;"),
        vec!["eDP-1".to_string(), "DP-2;x".to_string()]
    );
}

#[test]
fn a_short_screen_list_stops_where_it_breaks() {
    assert_eq!(
        screens("5:eDP-1:0:0:1800:1125;9:DP-2"),
        vec!["eDP-1".to_string()]
    );
    assert!(screens("0::0:0:1:1;").is_empty());
}
