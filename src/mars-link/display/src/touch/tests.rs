use super::*;

fn touch(points: &[(i64, f64, f64)]) -> Input {
    Input {
        touch: Some(
            points
                .iter()
                .map(|&(id, x, y)| Contact { id, x, y })
                .collect(),
        ),
        ..Input::default()
    }
}

fn at(x: f64, y: f64) -> Act {
    Act::Move(Spot { x, y })
}

#[test]
fn a_tap_clicks_where_the_finger_landed() {
    let now = Instant::now();
    let mut gestures = Gestures::default();
    assert_eq!(
        gestures.act(touch(&[(0, 0.5, 0.5)]), now),
        vec![at(0.5, 0.5)]
    );
    assert_eq!(
        gestures.act(touch(&[]), now + Duration::from_millis(80)),
        vec![
            at(0.5, 0.5),
            Act::Press(Button::Left),
            Act::Release(Button::Left)
        ]
    );
}

#[test]
fn a_moving_finger_drags_from_where_it_landed() {
    let now = Instant::now();
    let mut gestures = Gestures::default();
    gestures.act(touch(&[(0, 0.2, 0.2)]), now);
    assert_eq!(
        gestures.act(touch(&[(0, 0.3, 0.2)]), now),
        vec![at(0.2, 0.2), Act::Press(Button::Left), at(0.3, 0.2)]
    );
    assert_eq!(
        gestures.act(touch(&[(0, 0.4, 0.2)]), now),
        vec![at(0.4, 0.2)]
    );
    assert_eq!(
        gestures.act(touch(&[]), now),
        vec![at(0.4, 0.2), Act::Release(Button::Left)]
    );
}

#[test]
fn a_finger_held_still_presses_after_a_moment() {
    let now = Instant::now();
    let mut gestures = Gestures::default();
    gestures.act(touch(&[(0, 0.2, 0.2)]), now);
    assert!(gestures.act(touch(&[(0, 0.201, 0.2)]), now).is_empty());
    assert_eq!(
        gestures.act(touch(&[(0, 0.201, 0.2)]), now + PRESS_AFTER),
        vec![at(0.2, 0.2), Act::Press(Button::Left), at(0.201, 0.2)]
    );
}

#[test]
fn two_fingers_scroll_the_content_with_them_without_clicking() {
    let now = Instant::now();
    let mut gestures = Gestures::default();
    gestures.act(touch(&[(0, 0.4, 0.5)]), now);
    assert!(
        gestures
            .act(touch(&[(0, 0.4, 0.5), (1, 0.6, 0.5)]), now)
            .is_empty()
    );
    let acts = gestures.act(touch(&[(0, 0.4, 0.4), (1, 0.6, 0.4)]), now);
    let [Act::Move(spot), Act::Scroll { dx, dy }] = acts[..] else {
        panic!("{acts:?}");
    };
    assert!((spot.x - 0.5).abs() < 1e-9 && (spot.y - 0.4).abs() < 1e-9);
    assert!(dx.abs() < 1e-9 && (dy - 0.1).abs() < 1e-9);
    assert!(gestures.act(touch(&[(1, 0.6, 0.4)]), now).is_empty());
    assert!(gestures.act(touch(&[]), now).is_empty());
}

#[test]
fn a_two_finger_tap_is_a_right_click() {
    let now = Instant::now();
    let mut gestures = Gestures::default();
    gestures.act(touch(&[(0, 0.4, 0.5), (1, 0.6, 0.5)]), now);
    assert_eq!(
        gestures.act(touch(&[]), now + Duration::from_millis(120)),
        vec![
            at(0.4, 0.5),
            Act::Press(Button::Right),
            Act::Release(Button::Right)
        ]
    );
}

#[test]
fn a_pen_presses_at_once_and_a_cancel_lets_go() {
    let now = Instant::now();
    let mut gestures = Gestures::default();
    let pen = Input {
        tool: Tool::Stylus,
        ..touch(&[(0, 0.1, 0.9)])
    };
    assert_eq!(
        gestures.act(pen, now),
        vec![at(0.1, 0.9), Act::Press(Button::Left)]
    );
    let cancel = Input {
        cancel: true,
        ..touch(&[])
    };
    assert_eq!(
        gestures.act(cancel, now),
        vec![at(0.1, 0.9), Act::Release(Button::Left)]
    );
}

#[test]
fn a_mouse_moves_and_clicks_by_its_button_mask() {
    let now = Instant::now();
    let mut gestures = Gestures::default();
    let moved = |x: f64, buttons: u32| Input {
        pointer: Some(Spot { x, y: 0.5 }),
        buttons,
        ..Input::default()
    };
    assert_eq!(gestures.act(moved(1.4, 0), now), vec![at(1.0, 0.5)]);
    assert_eq!(
        gestures.act(moved(0.5, PRIMARY | SECONDARY), now),
        vec![
            at(0.5, 0.5),
            Act::Press(Button::Left),
            Act::Press(Button::Right)
        ]
    );
    assert_eq!(
        gestures.act(moved(0.5, SECONDARY), now),
        vec![at(0.5, 0.5), Act::Release(Button::Left)]
    );
}

#[test]
fn the_wheel_turns_android_up_into_wayland_up() {
    let mut gestures = Gestures::default();
    let input: Input = serde_json::from_str(r#"{"wheel": {"dx": 0, "dy": 1}}"#).expect("json");
    assert_eq!(
        gestures.act(input, Instant::now()),
        vec![Act::Wheel { dx: 0.0, dy: -1.0 }]
    );
}

#[test]
fn every_click_and_scroll_lands_on_the_last_spot_first() {
    let now = Instant::now();
    let mut gestures = Gestures::default();
    gestures.act(touch(&[(0, 0.5, 0.5)]), now);
    assert_eq!(
        gestures.act(touch(&[]), now + Duration::from_millis(80)),
        vec![
            at(0.5, 0.5),
            Act::Press(Button::Left),
            Act::Release(Button::Left)
        ]
    );
    let wheel: Input = serde_json::from_str(r#"{"wheel": {"dx": 0, "dy": 1}}"#).expect("json");
    assert_eq!(
        gestures.act(wheel, now),
        vec![at(0.5, 0.5), Act::Wheel { dx: 0.0, dy: -1.0 }]
    );
    gestures.act(touch(&[(0, 0.2, 0.2)]), now);
    assert_eq!(
        gestures.act(touch(&[(0, 0.3, 0.2)]), now),
        vec![at(0.2, 0.2), Act::Press(Button::Left), at(0.3, 0.2)]
    );
    assert_eq!(
        gestures.act(touch(&[]), now),
        vec![at(0.3, 0.2), Act::Release(Button::Left)]
    );
}

#[test]
fn stopping_mid_drag_lets_every_button_go_where_the_pointer_is() {
    let now = Instant::now();
    let mut gestures = Gestures::default();
    assert!(gestures.stop().is_empty());
    gestures.act(touch(&[(0, 0.2, 0.2)]), now);
    gestures.act(touch(&[(0, 0.4, 0.2)]), now);
    assert_eq!(
        gestures.stop(),
        vec![at(0.4, 0.2), Act::Release(Button::Left)]
    );
    assert!(gestures.stop().is_empty());
    let mouse = Input {
        pointer: Some(Spot { x: 0.7, y: 0.7 }),
        buttons: PRIMARY | SECONDARY,
        ..Input::default()
    };
    gestures.act(mouse, now);
    assert_eq!(
        gestures.stop(),
        vec![
            at(0.7, 0.7),
            Act::Release(Button::Left),
            Act::Release(Button::Right)
        ]
    );
}

#[test]
fn packets_read_as_the_contract_writes_them() {
    let input: Input =
        serde_json::from_str(r#"{"touch": [{"id": 3, "x": 0.25, "y": 0.75}], "tool": "stylus"}"#)
            .expect("json");
    assert_eq!(input.tool, Tool::Stylus);
    assert_eq!(input.touch.map(|contacts| contacts.len()), Some(1));
    let cancel: Input =
        serde_json::from_str(r#"{"touch": [], "tool": "finger", "cancel": true}"#).expect("json");
    assert!(cancel.cancel);
}
