use super::*;

const LAPTOP: Rect = Rect {
    x: 0,
    y: 0,
    width: 1800,
    height: 1125,
};

#[test]
fn a_tablet_on_the_right_gets_the_shared_part_of_the_right_edge() {
    let tablet = Rect {
        x: 1800,
        y: 249,
        width: 1400,
        height: 876,
    };
    let edge = touching(&LAPTOP, &tablet).expect("touches");
    assert_eq!(
        edge,
        Edge {
            side: Side::Right,
            across: 1800,
            from: 249,
            to: 1124
        }
    );
    assert_eq!(edge.portal_line(), (1800, 249, 1800, 1124));
    assert_eq!(edge.laptop_side(), 1799);
}

#[test]
fn a_portrait_tablet_taller_than_the_screen_shares_only_the_screen_height() {
    let tablet = Rect {
        x: -876,
        y: -100,
        width: 876,
        height: 1400,
    };
    let edge = touching(&LAPTOP, &tablet).expect("touches");
    assert_eq!(
        (edge.side, edge.across, edge.from, edge.to),
        (Side::Left, 0, 0, 1124)
    );
    assert_eq!(edge.laptop_side(), 0);
}

#[test]
fn above_and_below_run_along_x() {
    let phone = Rect {
        x: 700,
        y: 1125,
        width: 384,
        height: 832,
    };
    let edge = touching(&LAPTOP, &phone).expect("touches");
    assert_eq!(edge.portal_line(), (700, 1125, 1083, 1125));
    assert_eq!(edge.laptop_side(), 1124);
}

#[test]
fn corners_and_gaps_make_no_barrier() {
    let corner = Rect {
        x: 1800,
        y: 1125,
        width: 100,
        height: 100,
    };
    let apart = Rect {
        x: 1801,
        y: 0,
        width: 100,
        height: 100,
    };
    assert_eq!(touching(&LAPTOP, &corner), None);
    assert_eq!(touching(&LAPTOP, &apart), None);
}

#[test]
fn a_tablet_on_the_left_arms_the_whole_left_side_as_hyprland_wants() {
    let tablet = Rect {
        x: -1400,
        y: 249,
        width: 1400,
        height: 876,
    };
    let plan = barriers(&[LAPTOP], [("tab", tablet)], &[]);
    assert!(plan.blocked.is_empty());
    let [barrier] = plan.barriers.as_slice() else {
        panic!("one barrier, got {plan:?}");
    };
    assert_eq!(barrier.id, 1);
    assert_eq!(barrier.edge.portal_line(), (0, 0, 0, 1124));
    assert!(valid_for_hyprland(&[LAPTOP], barrier.edge.portal_line()));
    assert!(!valid_for_hyprland(&[LAPTOP], (0, 249, 0, 1124)));
    assert_eq!(barrier.stretches[0].edge.from, 249);
    assert_eq!(barrier.stretches[0].edge.to, 1124);
}

#[test]
fn hyprland_refuses_slanted_empty_and_shared_lines() {
    let right = Rect { x: 1800, ..LAPTOP };
    assert!(!valid_for_hyprland(&[LAPTOP], (0, 0, 10, 10)));
    assert!(!valid_for_hyprland(&[LAPTOP], (0, 5, 0, 5)));
    assert!(valid_for_hyprland(&[LAPTOP], (0, 1124, 0, 0)));
    assert!(!valid_for_hyprland(&[LAPTOP, right], (1800, 0, 1800, 1124)));
    assert!(!valid_for_hyprland(&[LAPTOP], (1801, 0, 1801, 1124)));
    assert!(!valid_for_hyprland(&[], (0, 0, 0, 1124)));
}

#[test]
fn every_whole_side_is_valid_for_hyprland() {
    for side in SIDES {
        assert!(valid_for_hyprland(
            &[LAPTOP],
            whole_side(&LAPTOP, side).portal_line()
        ));
    }
    assert_eq!(
        whole_side(&LAPTOP, Side::Right).portal_line(),
        (1800, 0, 1800, 1124)
    );
    assert_eq!(
        whole_side(&LAPTOP, Side::Below).portal_line(),
        (0, 1125, 1799, 1125)
    );
}

#[test]
fn two_devices_on_one_side_share_one_barrier_and_the_cursor_picks_between_them() {
    let tablet = Rect {
        x: 1800,
        y: 0,
        width: 700,
        height: 438,
    };
    let phone = Rect {
        x: 1800,
        y: 700,
        width: 384,
        height: 832,
    };
    let plan = barriers(&[LAPTOP], [("tab", tablet), ("phone", phone)], &[]);
    let [barrier] = plan.barriers.as_slice() else {
        panic!("one barrier, got {plan:?}");
    };
    assert_eq!(barrier.devices().collect::<Vec<_>>(), ["tab", "phone"]);
    let (stretch, at) = barrier.entry((1799.0, 100.0)).expect("an entry");
    assert_eq!((stretch.device.as_str(), at), ("tab", (1799.0, 100.0)));
    let (stretch, at) = barrier.entry((1799.0, 900.0)).expect("an entry");
    assert_eq!((stretch.device.as_str(), at), ("phone", (1799.0, 900.0)));
    let (stretch, at) = barrier.entry((1799.0, 500.0)).expect("an entry");
    assert_eq!((stretch.device.as_str(), at), ("tab", (1799.0, 437.0)));
    let (stretch, at) = barrier.entry((1799.0, 650.0)).expect("an entry");
    assert_eq!((stretch.device.as_str(), at), ("phone", (1799.0, 700.0)));
}

#[test]
fn an_entry_off_the_device_is_clamped_onto_it() {
    let phone = Rect {
        x: 700,
        y: 1125,
        width: 384,
        height: 832,
    };
    let plan = barriers(&[LAPTOP], [("phone", phone)], &[]);
    let barrier = &plan.barriers[0];
    assert_eq!(barrier.edge.portal_line(), (0, 1125, 1799, 1125));
    let (_, at) = barrier.entry((100.0, 1124.0)).expect("an entry");
    assert_eq!(at, (700.0, 1124.0));
    let (_, at) = barrier.entry((1700.0, 1124.0)).expect("an entry");
    assert_eq!(at, (1083.0, 1124.0));
}

#[test]
fn a_side_another_screen_touches_is_never_armed() {
    let monitor = Rect {
        x: 1800,
        y: -1000,
        width: 1920,
        height: 1080,
    };
    let tablet = Rect {
        x: 1800,
        y: 80,
        width: 1400,
        height: 876,
    };
    let plan = barriers(&[LAPTOP, monitor], [("tab", tablet)], &[]);
    assert!(!valid_for_hyprland(
        &[LAPTOP, monitor],
        whole_side(&LAPTOP, Side::Right).portal_line()
    ));
    assert_eq!(
        plan.blocked,
        [Blocked {
            device: "tab".into(),
            side: Side::Right,
            screen: LAPTOP,
        }]
    );
    let [barrier] = plan.barriers.as_slice() else {
        panic!("one barrier, got {plan:?}");
    };
    assert_eq!(barrier.edge.side, Side::Below);
    assert_eq!(barrier.edge.portal_line(), (1800, 80, 3719, 80));
    assert!(valid_for_hyprland(
        &[LAPTOP, monitor],
        barrier.edge.portal_line()
    ));
}

#[test]
fn a_device_touching_only_another_device_gets_no_barrier() {
    let tablet = Rect {
        x: 1800,
        y: 249,
        width: 1400,
        height: 876,
    };
    let phone = Rect {
        x: 3200,
        y: 300,
        width: 400,
        height: 800,
    };
    let plan = barriers(&[LAPTOP], [("tab", tablet), ("phone", phone)], &[]);
    let [barrier] = plan.barriers.as_slice() else {
        panic!("one barrier, got {plan:?}");
    };
    assert_eq!(barrier.devices().collect::<Vec<_>>(), ["tab"]);
}

#[test]
fn a_phone_beside_a_tablet_used_as_a_screen_gets_the_outputs_whole_side() {
    let shown = Shown {
        place: Rect {
            x: 1800,
            y: 249,
            width: 1400,
            height: 876,
        },
        output: Rect {
            x: 1800,
            y: 249,
            width: 1500,
            height: 1000,
        },
    };
    let phone = Rect {
        x: 3200,
        y: 300,
        width: 400,
        height: 800,
    };
    let screens = [LAPTOP, shown.output];
    let plan = barriers(&screens, [("phone", phone)], &[shown]);
    let [barrier] = plan.barriers.as_slice() else {
        panic!("one barrier, got {plan:?}");
    };
    assert_eq!(barrier.edge.portal_line(), (3300, 249, 3300, 1248));
    assert!(valid_for_hyprland(&screens, barrier.edge.portal_line()));
    assert_eq!(
        barrier.stretches,
        [Stretch {
            device: "phone".into(),
            edge: Edge {
                side: Side::Right,
                across: 3300,
                from: 307,
                to: 1220,
            },
        }]
    );
    let touching_the_output = Rect { x: 3300, ..phone };
    let plan = barriers(&screens, [("phone", touching_the_output)], &[shown]);
    assert_eq!(plan.barriers.len(), 1);
    assert_eq!(plan.barriers[0].stretches.len(), 1);
    assert_eq!(plan.barriers[0].stretches[0].edge.from, 300);
}

#[test]
fn barriers_are_numbered_from_one_per_screen_and_side() {
    let left = Rect {
        x: -876,
        y: 0,
        width: 876,
        height: 1400,
    };
    let right = Rect {
        x: 1800,
        y: 0,
        width: 1400,
        height: 876,
    };
    let plan = barriers(&[LAPTOP], [("left", left), ("right", right)], &[]);
    let ids: Vec<(u32, Side)> = plan.barriers.iter().map(|b| (b.id, b.edge.side)).collect();
    assert_eq!(ids, [(1, Side::Right), (2, Side::Left)]);
}
