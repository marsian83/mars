use std::fmt::Write;

use super::builder::{Builder, Channels};
use super::rack::{Effect, Stage};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Source {
    Builtin(&'static str),
    Ladspa {
        file: &'static str,
        label: &'static str,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Plugin {
    pub name: String,
    pub source: Source,
    pub controls: Vec<(&'static str, f64)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Port {
    pub node: String,
    pub port: &'static str,
}

impl Port {
    pub(super) fn of(node: &str, port: &'static str) -> Port {
        Port {
            node: node.to_string(),
            port,
        }
    }

    pub(super) fn path(&self) -> String {
        format!("{}:{}", self.node, self.port)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Link {
    pub from: Port,
    pub to: Port,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Graph {
    pub plugins: Vec<Plugin>,
    pub links: Vec<Link>,
    pub inputs: Vec<Port>,
    pub outputs: Vec<Port>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Frame {
    pub channels: Channels,
    pub same_sound: bool,
    pub balance: f64,
    pub boost_db: f64,
    pub heard: bool,
}

impl Frame {
    pub(super) const OUTPUT: Frame = Frame {
        channels: Channels::Stereo,
        same_sound: false,
        balance: 0.0,
        boost_db: 0.0,
        heard: false,
    };

    fn is_plain(&self) -> bool {
        self.balance.abs() < f64::EPSILON
            && self.boost_db.abs() < f64::EPSILON
            && !self.heard
            && !self.same_sound
    }
}

#[must_use]
pub(super) fn compile(rack: &[Stage], frame: Frame) -> Option<Graph> {
    let playing: Vec<&Effect> = rack.iter().filter(|s| s.on).map(|s| &s.effect).collect();
    if playing.is_empty() && frame.is_plain() {
        return None;
    }
    let mut builder = Builder::new(frame.channels);
    if frame.channels == Channels::Mono {
        builder.input_level(frame.boost_db);
    }
    for (index, effect) in playing.into_iter().enumerate() {
        builder.effect(&format!("s{index}"), effect);
    }
    if frame.same_sound {
        builder.same_sound();
    }
    builder.balance(frame.balance);
    Some(builder.finish())
}

impl Graph {
    #[must_use]
    pub(super) fn same_shape(&self, other: &Graph) -> bool {
        let shape = |g: &Graph| -> Vec<(String, Source, Vec<&'static str>)> {
            g.plugins
                .iter()
                .map(|p| {
                    let ports = p.controls.iter().map(|&(port, _)| port).collect();
                    (p.name.clone(), p.source, ports)
                })
                .collect()
        };
        shape(self) == shape(other)
            && self.links == other.links
            && self.inputs == other.inputs
            && self.outputs == other.outputs
    }

    #[must_use]
    pub(super) fn controls_changed_since(&self, before: &Graph) -> Vec<(String, f64)> {
        let mut changed = Vec::new();
        for (now, then) in self.plugins.iter().zip(&before.plugins) {
            for (&(port, value), &(_, old)) in now.controls.iter().zip(&then.controls) {
                if (value - old).abs() > f64::EPSILON {
                    changed.push((format!("{}:{port}", now.name), value));
                }
            }
        }
        changed
    }

    pub(super) fn ladspa_files(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.plugins.iter().filter_map(|p| match p.source {
            Source::Ladspa { file, .. } => Some(file),
            Source::Builtin(_) => None,
        })
    }

    #[must_use]
    pub(super) fn spa_json(&self) -> String {
        let mut text = String::from("{ nodes = [\n");
        for plugin in &self.plugins {
            text.push_str("    { ");
            match plugin.source {
                Source::Builtin(label) => {
                    write!(text, "type = builtin label = {label}").expect("writing to a String");
                }
                Source::Ladspa { file, label } => {
                    write!(text, "type = ladspa plugin = {file} label = {label}")
                        .expect("writing to a String");
                }
            }
            write!(text, " name = {}", quoted(&plugin.name)).expect("writing to a String");
            if !plugin.controls.is_empty() {
                text.push_str(" control = {");
                for &(port, value) in &plugin.controls {
                    write!(text, " {} = {}", quoted(port), number(value))
                        .expect("writing to a String");
                }
                text.push_str(" }");
            }
            text.push_str(" }\n");
        }
        text.push_str("  ]\n  links = [\n");
        for link in &self.links {
            writeln!(
                text,
                "    {{ output = {} input = {} }}",
                quoted(&link.from.path()),
                quoted(&link.to.path())
            )
            .expect("writing to a String");
        }
        let ports = |ports: &[Port]| {
            ports
                .iter()
                .map(|p| quoted(&p.path()))
                .collect::<Vec<_>>()
                .join(" ")
        };
        write!(
            text,
            "  ]\n  inputs = [ {} ]\n  outputs = [ {} ]\n}}",
            ports(&self.inputs),
            ports(&self.outputs)
        )
        .expect("writing to a String");
        text
    }
}

#[must_use]
pub(super) fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

#[must_use]
pub(super) fn number(value: f64) -> String {
    let rounded = format!("{value:.6}");
    rounded
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::super::rack::{self, Preset};
    use super::*;
    use serde_json::json;

    #[test]
    fn flat_and_all_off_load_nothing() {
        assert!(compile(&Preset::Flat.rack(), Frame::OUTPUT).is_none());
        let mut rack = Preset::Warm.rack();
        for stage in &mut rack {
            stage.on = false;
        }
        assert!(compile(&rack, Frame::OUTPUT).is_none());
    }

    #[test]
    fn only_switched_on_effects_load() {
        let rack = Preset::Warm.rack();
        let without_compressor = rack::set(&rack, "/3/on", json!(false)).unwrap();
        let full = compile(&rack, Frame::OUTPUT).unwrap();
        let lean = compile(&without_compressor, Frame::OUTPUT).unwrap();
        assert_eq!(full.ladspa_files().filter(|&f| f == "sc4_1882").count(), 3);
        assert_eq!(lean.ladspa_files().filter(|&f| f == "sc4_1882").count(), 2);
    }

    #[test]
    fn a_dragged_value_keeps_the_shape_and_names_its_ports() {
        let rack = Preset::Warm.rack();
        let louder = rack::set(&rack, "/2/bands/1/gain", json!(4)).unwrap();
        let (before, after) = (
            compile(&rack, Frame::OUTPUT).unwrap(),
            compile(&louder, Frame::OUTPUT).unwrap(),
        );
        assert!(after.same_shape(&before));
        assert_eq!(
            after.controls_changed_since(&before),
            vec![
                ("s2_l_band1_0:Gain".to_string(), 4.0),
                ("s2_r_band1_0:Gain".to_string(), 4.0)
            ]
        );
    }

    #[test]
    fn switching_a_band_changes_the_shape() {
        let rack = Preset::Warm.rack();
        let with_high = rack::set(&rack, "/4/bands/2/on", json!(true)).unwrap();
        assert!(
            !compile(&with_high, Frame::OUTPUT)
                .unwrap()
                .same_shape(&compile(&rack, Frame::OUTPUT).unwrap())
        );
    }

    #[test]
    fn every_port_linked_to_exists_once() {
        let graph = compile(&Preset::Warm.rack(), Frame::OUTPUT).unwrap();
        let names: Vec<&str> = graph.plugins.iter().map(|p| p.name.as_str()).collect();
        let mut unique = names.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), names.len());
        for link in &graph.links {
            assert!(
                names.contains(&link.from.node.as_str()),
                "{}",
                link.from.path()
            );
            assert!(names.contains(&link.to.node.as_str()), "{}", link.to.path());
        }
        let fed: Vec<String> = graph.links.iter().map(|l| l.to.path()).collect();
        let mut once = fed.clone();
        once.sort_unstable();
        once.dedup();
        assert_eq!(once.len(), fed.len(), "an input fed twice");
    }

    #[test]
    fn balance_alone_makes_a_chain_and_drags_live() {
        let at = |balance| Frame {
            balance,
            ..Frame::OUTPUT
        };
        let left = compile(&[], at(-0.5)).unwrap();
        let right = compile(&[], at(0.25)).unwrap();
        assert!(right.same_shape(&left));
        assert_eq!(
            right.controls_changed_since(&left),
            vec![
                ("balance_l:Mult".to_string(), 0.75),
                ("balance_r:Mult".to_string(), 1.0)
            ]
        );
    }

    #[test]
    fn the_same_sound_alone_makes_a_chain_that_ends_in_the_balance() {
        let same = Frame {
            same_sound: true,
            ..Frame::OUTPUT
        };
        let graph = compile(&[], same).unwrap();
        let halves = vec![("Gain 1", 0.5), ("Gain 2", 0.5)];
        for side in ["same_l", "same_r"] {
            let mixer = graph.plugins.iter().find(|p| p.name == side).unwrap();
            assert_eq!(mixer.controls, halves);
            let fed: Vec<String> = graph
                .links
                .iter()
                .filter(|link| link.to.node == side)
                .map(|link| link.from.path())
                .collect();
            assert_eq!(fed, ["in_l:Out", "in_r:Out"]);
        }
        assert_eq!(
            graph.outputs,
            [Port::of("balance_l", "Out"), Port::of("balance_r", "Out")]
        );
        let moved = Frame {
            balance: 1.0,
            ..same
        };
        assert!(compile(&[], moved).unwrap().same_shape(&graph));
    }

    #[test]
    fn the_same_sound_comes_after_the_effects_and_is_no_part_of_a_chain_without_it() {
        let rack = Preset::Warm.rack();
        let apart = compile(&rack, Frame::OUTPUT).unwrap();
        assert!(!apart.plugins.iter().any(|p| p.name.starts_with("same")));
        let same = Frame {
            same_sound: true,
            ..Frame::OUTPUT
        };
        let same = compile(&rack, same).unwrap();
        let names = |graph: &Graph| -> Vec<String> {
            graph.plugins.iter().map(|p| p.name.clone()).collect()
        };
        let (before_balance, balance) = names(&apart).split_last_chunk::<2>().map_or_else(
            || (Vec::new(), Vec::new()),
            |(effects, balance)| (effects.to_vec(), balance.to_vec()),
        );
        let mixers = vec!["same_l".to_string(), "same_r".to_string()];
        assert_eq!(names(&same), [before_balance, mixers, balance].concat());
        let into = |graph: &Graph, node: &str| -> Vec<String> {
            let links = graph.links.iter().filter(|link| link.to.node == node);
            links.map(|link| link.from.path()).collect()
        };
        let last_effects = [into(&apart, "balance_l"), into(&apart, "balance_r")].concat();
        assert_eq!(into(&same, "same_l"), last_effects);
        assert_eq!(into(&same, "same_r"), last_effects);
        assert_eq!(into(&same, "balance_l"), ["same_l:Out"]);
        assert_eq!(into(&same, "balance_r"), ["same_r:Out"]);
    }

    #[test]
    fn a_microphone_chain_is_one_channel() {
        let voice = compile(
            &Preset::Voice.rack(),
            Frame {
                channels: Channels::Mono,
                same_sound: false,
                balance: 0.0,
                boost_db: 6.0,
                heard: false,
            },
        )
        .unwrap();
        assert_eq!(voice.inputs.len(), 1);
        assert_eq!(voice.outputs.len(), 1);
        assert!(voice.ladspa_files().any(|f| f == "librnnoise_ladspa"));
        assert!(voice.ladspa_files().any(|f| f == "sc4m_1916"));
        let names: Vec<&str> = voice.plugins.iter().map(|p| p.name.as_str()).collect();
        for link in &voice.links {
            assert!(
                names.contains(&link.from.node.as_str()),
                "{}",
                link.from.path()
            );
            assert!(names.contains(&link.to.node.as_str()), "{}", link.to.path());
        }
    }

    #[test]
    fn numbers_are_short_and_strings_escaped() {
        assert_eq!(number(0.398_107_170_553_497), "0.398107");
        assert_eq!(number(-8.0), "-8");
        assert_eq!(quoted("a\"b"), "\"a\\\"b\"");
    }
}
