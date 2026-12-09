use super::super::graph;
use super::*;

#[test]
fn the_front_says_which_device_it_is_for() {
    let text = front_text(Direction::Output, "alsa_output.speaker");
    assert_eq!(front_device(&text), Some("alsa_output.speaker"));
}

#[test]
fn effects_start_switched_off_behind_the_front() {
    let wanted = Wanted {
        device: "dev".into(),
        graph: graph::compile(
            &super::super::rack::Preset::Warm.rack(),
            graph::Frame::OUTPUT,
        )
        .unwrap(),
        hear: false,
    };
    let text = effects_text(Direction::Output, Slot::Second, &wanted);
    assert!(
        text.contains("node.name = \"mars-sound.output-b\""),
        "{text}"
    );
    assert!(text.contains("filter.smart.name = \"mars-sound.output.effects\""));
    assert!(text.contains("filter.smart.after = [ \"mars-sound.output\" ]"));
    assert!(text.contains("filter.smart.disabled = true"));
}
