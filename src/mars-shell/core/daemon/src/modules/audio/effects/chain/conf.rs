use super::super::graph;
use super::Wanted;
use super::direction::{Direction, Part, Slot};
use super::system::SWITCHED_OFF;

const CONF_HEAD: &str = "context.properties = { log.level = 0 }
context.spa-libs = {
  audio.convert.* = audioconvert/libspa-audioconvert
  support.* = support/libspa-support
}
context.modules = [
  { name = libpipewire-module-rt flags = [ ifexists nofail ] }
  { name = libpipewire-module-protocol-native }
  { name = libpipewire-module-client-node }
  { name = libpipewire-module-adapter }
";

pub(super) fn smart(direction: Direction, part: Part, device: &str) -> String {
    let (media_class, channels) = match direction {
        Direction::Output => ("Audio/Sink", "FL FR"),
        Direction::Input => ("Audio/Source", "MONO"),
    };
    let node = graph::quoted(&direction.node(part));
    let device = graph::quoted(device);
    let placed = if matches!(part, Part::Effects(_)) {
        format!(
            "filter.smart.name = {} filter.smart.after = [ {} ] {SWITCHED_OFF} = true",
            graph::quoted(&direction.effects_name()),
            graph::quoted(&direction.node(Part::Front)),
        )
    } else if direction == Direction::Input {
        format!("filter.smart.name = {node} filter.smart.targetable = true")
    } else {
        format!("filter.smart.name = {node}")
    };
    format!(
        "node.name = {node} media.class = {media_class} audio.position = [ {channels} ]
        filter.smart = true {placed}
        filter.smart.target = {{ node.name = {device} }}"
    )
}

pub(super) fn inner(direction: Direction, part: Part) -> String {
    let side = match direction {
        Direction::Output => "playback",
        Direction::Input => "capture",
    };
    let channels = match direction {
        Direction::Output => "audio.position = [ FL FR ] stream.dont-remix = true",
        Direction::Input => "audio.position = [ MONO ]",
    };
    format!(
        "node.name = {} node.passive = true {channels}",
        graph::quoted(&format!("{}.{side}", direction.node(part)))
    )
}

pub(super) fn sides(direction: Direction, part: Part, device: &str) -> (String, String) {
    let outer = smart(direction, part, device);
    let inner = inner(direction, part);
    match direction {
        Direction::Output => (outer, inner),
        Direction::Input => (inner, outer),
    }
}

pub(super) fn front_text(direction: Direction, device: &str) -> String {
    let (capture, playback) = sides(direction, Part::Front, device);
    format!(
        "{CONF_HEAD}  {{ name = libpipewire-module-loopback
    args = {{
      node.description = \"Sound effects\"
      capture.props = {{ {capture} }}
      playback.props = {{ {playback} }}
    }}
  }}
]
"
    )
}

pub(super) fn effects_text(direction: Direction, slot: Slot, wanted: &Wanted) -> String {
    let (capture, playback) = sides(direction, Part::Effects(slot), &wanted.device);
    format!(
        "{CONF_HEAD}  {{ name = libpipewire-module-filter-chain
    args = {{
      node.description = \"Sound effects chain\"
      media.name = \"Sound effects\"
      filter.graph = {graph}
      capture.props = {{ {capture} }}
      playback.props = {{ {playback} }}
    }}
  }}
]
",
        graph = wanted.graph.spa_json(),
    )
}

pub(super) fn hear_text(direction: Direction) -> String {
    let node = direction.node(Part::Hear);
    format!(
        "{CONF_HEAD}  {{ name = libpipewire-module-loopback
    args = {{
      node.description = \"Hear yourself\"
      capture.props = {{ node.name = {} target.object = {} audio.position = [ MONO ] }}
      playback.props = {{ node.name = {} audio.position = [ MONO ] }}
    }}
  }}
]
",
        graph::quoted(&node),
        graph::quoted(&direction.node(Part::Front)),
        graph::quoted(&format!("{node}.playback")),
    )
}

pub(super) fn front_device(text: &str) -> Option<&str> {
    const TARGET: &str = "filter.smart.target = { node.name = \"";
    let start = text.find(TARGET)? + TARGET.len();
    let length = text[start..].find('"')?;
    Some(&text[start..start + length])
}
