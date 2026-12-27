use std::mem;
use std::path::PathBuf;

use serde_json::{Map, Value, json};
use tokio::time::Instant;

use super::super::endpoints::Endpoint;
use super::super::pw::Model;
use super::builder::Channels;
use super::chain::{self, Chain, Direction, Wanted};
use super::graph::{self, Frame};
use super::rack::{self, EditError, Preset, Stage};
use super::response;
use super::saved::{Saved, Tuning};
use crate::args;
use crate::mailbox::CmdError;
use crate::util::named_presets::PresetError;
use crate::util::xdg;

const VERBS: [&str; 12] = [
    "audio.effects.preset",
    "audio.effects.set",
    "audio.effects.insert",
    "audio.effects.remove",
    "audio.effects.move",
    "audio.effects.output",
    "audio.effects.save",
    "audio.effects.update",
    "audio.effects.rename",
    "audio.effects.forget",
    "audio.effects.undo",
    "audio.effects.bypass",
];
const MIC_BOOST_MOST_DB: f64 = 24.0;

#[derive(Clone, Copy)]
pub(in super::super) struct Defaults<'names> {
    pub output: Option<&'names str>,
    pub input: Option<&'names str>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Loses {
    Something,
    Nothing,
}

#[derive(Default)]
struct Playing {
    wanted: Option<Wanted>,
    missing: Vec<&'static str>,
}

pub(in super::super) struct Tuner {
    saved_at: PathBuf,
    saved: Saved,
    before_loss: Option<Saved>,
    output: Chain,
    input: Chain,
    bypassed: Option<u32>,
    missing: Vec<&'static str>,
    failed: Option<String>,
    same_sound: bool,
}

#[must_use]
pub(in super::super) fn is_effects_verb(verb: &str) -> bool {
    VERBS.contains(&verb)
}

fn sound_dir() -> PathBuf {
    xdg::state().join("mars/sound")
}

fn index_arg(args: &Value, key: &str) -> Result<usize, CmdError> {
    args.get(key)
        .and_then(Value::as_u64)
        .and_then(|i| usize::try_from(i).ok())
        .ok_or_else(|| CmdError::bad_request(format!("{key}: a stage's index")))
}

impl From<EditError> for CmdError {
    fn from(error: EditError) -> CmdError {
        CmdError::bad_request(error.to_string())
    }
}

fn edited_rack(stages: &[Stage], verb: &str, args: &Value) -> Result<Vec<Stage>, CmdError> {
    let value = || args.get("value").cloned().unwrap_or(Value::Null);
    let edited = match verb {
        "audio.effects.set" => rack::set(stages, args::filled_text(args, "path")?, value())?,
        "audio.effects.insert" => rack::insert(stages, args::filled_text(args, "path")?, value())?,
        "audio.effects.remove" => rack::remove(stages, args::filled_text(args, "path")?)?,
        "audio.effects.move" => {
            rack::reorder(stages, index_arg(args, "from")?, index_arg(args, "to")?)?
        }
        other => return Err(CmdError::unknown(format!("no command {other}"))),
    };
    Ok(edited)
}

fn with_output_settings(mut tuning: Tuning, args: &Value) -> Tuning {
    if let Some(balance) = args.get("balance").and_then(Value::as_f64) {
        tuning.balance = balance.clamp(-1.0, 1.0);
    }
    if let Some(loud) = args.get("loud").and_then(Value::as_bool) {
        tuning.loud = loud;
    }
    if let Some(boost) = args.get("boost").and_then(Value::as_f64) {
        tuning.boost = boost.clamp(0.0, MIC_BOOST_MOST_DB);
    }
    if let Some(hear) = args.get("hear").and_then(Value::as_bool) {
        tuning.hear = hear;
    }
    tuning
}

fn changed(
    saved: &mut Saved,
    before_loss: Option<&Saved>,
    verb: &str,
    args: &Value,
) -> Result<Loses, CmdError> {
    match verb {
        "audio.effects.save" => {
            let device = args::filled_text(args, "device")?;
            saved.save_preset(args::text(args, "name")?, device)?;
            Ok(Loses::Nothing)
        }
        "audio.effects.update" => {
            let device = args::filled_text(args, "device")?;
            let name = args::filled_text(args, "name")?;
            saved.update_preset(name, device)?;
            Ok(Loses::Something)
        }
        "audio.effects.rename" => {
            let name = args::filled_text(args, "name")?;
            saved.rename_preset(name, args::text(args, "to")?)?;
            Ok(Loses::Nothing)
        }
        "audio.effects.forget" => {
            saved.forget_preset(args::filled_text(args, "name")?)?;
            Ok(Loses::Something)
        }
        "audio.effects.undo" => {
            *saved = before_loss.cloned().ok_or(PresetError::NothingToUndo)?;
            Ok(Loses::Nothing)
        }
        _ => {
            let device = args::filled_text(args, "device")?;
            let earlier = saved.tuning(device);
            let drops_edits = verb == "audio.effects.preset" && saved.shown_preset(&earlier).edited;
            let tuning = tuned(saved, verb, args, earlier)?;
            saved.keep(device.to_string(), tuning);
            Ok(if drops_edits {
                Loses::Something
            } else {
                Loses::Nothing
            })
        }
    }
}

fn tuned(saved: &Saved, verb: &str, args: &Value, tuning: Tuning) -> Result<Tuning, CmdError> {
    match verb {
        "audio.effects.preset" => {
            let preset = args::filled_text(args, "name")?;
            let rack = saved
                .preset_rack(preset)
                .ok_or_else(|| CmdError::not_found(format!("no preset {preset}")))?;
            Ok(Tuning {
                preset: preset.to_string(),
                rack,
                ..tuning
            })
        }
        "audio.effects.output" => Ok(with_output_settings(tuning, args)),
        other => Ok(Tuning {
            rack: edited_rack(&tuning.rack, other, args)?,
            ..tuning
        }),
    }
}

impl Tuner {
    pub(in super::super) fn load() -> Tuner {
        let dir = sound_dir();
        let saved_at = dir.join("tuning.json");
        Tuner {
            saved: Saved::load(&saved_at),
            saved_at,
            before_loss: None,
            output: Chain::new(Direction::Output, &dir),
            input: Chain::new(Direction::Input, &dir),
            bypassed: None,
            missing: Vec::new(),
            failed: None,
            same_sound: false,
        }
    }

    pub(in super::super) fn play_same_sound(&mut self, on: bool) {
        self.same_sound = on;
    }

    pub(in super::super) async fn command(
        &mut self,
        verb: &str,
        args: &Value,
        model: &Model,
    ) -> Result<(), CmdError> {
        if verb == "audio.effects.bypass" {
            return self.bypass(args, model).await;
        }
        let mut next = self.saved.clone();
        let loses = changed(&mut next, self.before_loss.as_ref(), verb, args)?;
        next.save(&self.saved_at).map_err(|e| {
            CmdError::new("failed", format!("saving {}: {e}", self.saved_at.display()))
        })?;
        let before = mem::replace(&mut self.saved, next);
        self.before_loss = (loses == Loses::Something).then_some(before);
        Ok(())
    }

    async fn bypass(&mut self, args: &Value, model: &Model) -> Result<(), CmdError> {
        let on = args
            .get("on")
            .and_then(Value::as_bool)
            .ok_or_else(|| CmdError::bad_request("on: true or false".into()))?;
        let chain = if args.get("input").and_then(Value::as_bool) == Some(true) {
            &self.input
        } else {
            &self.output
        };
        let node = chain
            .live_node(model)
            .ok_or_else(|| CmdError::not_found("no effects are running".into()))?;
        chain::switch_off(node, on).await?;
        self.bypassed = on.then_some(node);
        Ok(())
    }

    fn frame(&self, tuning: &Tuning, direction: Direction) -> Frame {
        match direction {
            Direction::Output => Frame {
                same_sound: self.same_sound,
                balance: tuning.balance,
                ..Frame::OUTPUT
            },
            Direction::Input => Frame {
                channels: Channels::Mono,
                same_sound: false,
                balance: 0.0,
                boost_db: tuning.boost,
                heard: tuning.hear,
            },
        }
    }

    fn playing(&self, device: Option<&str>, direction: Direction) -> Playing {
        let Some(device) = device else {
            return Playing::default();
        };
        let tuning = self.saved.tuning(device);
        let frame = self.frame(&tuning, direction);
        let tuned = graph::compile(&tuning.rack, frame);
        let missing = tuned
            .as_ref()
            .map(chain::missing_plugins)
            .unwrap_or_default();
        let graph = if missing.is_empty() {
            tuned
        } else {
            graph::compile(&[], frame)
        };
        Playing {
            wanted: graph.map(|graph| Wanted {
                device: device.to_string(),
                graph,
                hear: frame.heard,
            }),
            missing,
        }
    }

    pub(in super::super) async fn follow(&mut self, defaults: Defaults<'_>, model: &Model) {
        let output = self.playing(defaults.output, Direction::Output);
        let input = self.playing(defaults.input, Direction::Input);
        let mut missing = [output.missing, input.missing].concat();
        missing.sort_unstable();
        missing.dedup();
        let output_done = self.output.apply(output.wanted, model).await;
        let input_done = self.input.apply(input.wanted, model).await;
        self.missing = missing;
        self.failed = match output_done.and(input_done) {
            Ok(()) => None,
            Err(error) => {
                log::warn!("sound effects: {error}");
                Some(error.to_string())
            }
        };
    }

    fn device_state(&self, device: &str) -> Value {
        let tuning = self.saved.tuning(device);
        let shown = self.saved.shown_preset(&tuning);
        json!({
            "preset": shown.name,
            "edited": shown.edited,
            "balance": tuning.balance,
            "loud": tuning.loud,
            "loudest": tuning.loudest(),
            "boost": tuning.boost,
            "hear": tuning.hear,
            "curve": response::equalizer_curve(&tuning.rack),
            "handles": response::handles(&tuning.rack),
            "transfers": response::transfers(&tuning.rack),
            "rack": tuning.rack,
        })
    }

    #[must_use]
    pub(in super::super) fn loudest(&self, device: &str) -> f64 {
        self.saved.tuning(device).loudest()
    }

    #[must_use]
    pub(in super::super) fn retires_at(&self) -> Option<Instant> {
        [self.output.retires_at(), self.input.retires_at()]
            .into_iter()
            .flatten()
            .min()
    }

    #[must_use]
    pub(in super::super) fn state(&self, devices: &[&Endpoint], model: &Model) -> Value {
        let devices: Map<String, Value> = devices
            .iter()
            .map(|device| (device.name.clone(), self.device_state(&device.name)))
            .collect();
        let running = self.output.running().map(|w| &w.device);
        let listening = self.input.running().map(|w| &w.device);
        let live_node = self.output.live_node(model);
        let live_input = self.input.live_node(model);
        json!({
            "devices": devices,
            "presets": Preset::ALL,
            "own_presets": self.saved.own_presets(),
            "undoable": self.before_loss.is_some(),
            "ranges": rack::ranges(),
            "curve_range": [response::LOWEST, response::HIGHEST],
            "transfer_range": [response::QUIETEST_IN, 0.0],
            "running": running,
            "listening": listening,
            "live": running.is_some() && live_node.is_some(),
            "bypassed": self.bypassed.is_some() && self.bypassed == live_node,
            "bypassed_input": self.bypassed.is_some() && self.bypassed == live_input,
            "listening_live": listening.is_some() && live_input.is_some(),
            "same_sound": self.same_sound,
            "missing": self.missing,
            "failed": self.failed,
        })
    }
}
