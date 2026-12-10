use std::collections::HashMap;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;

use super::endpoints::{self, Endpoint, Kind, Level, Read};
use super::pw::Model;
use super::tool;
use crate::mailbox::CmdError;

pub(super) const MUTE_MICROPHONES: &str = "audio.microphones";
const ECHO_WAIT: Duration = Duration::from_millis(500);
const SAME_VOLUME: f64 = 1e-3;

#[derive(Clone, Copy, Debug)]
struct Pending {
    volume: Option<f64>,
    muted: Option<bool>,
    until: Instant,
}

impl Pending {
    fn echoed_by(&self, level: Level) -> bool {
        self.volume
            .is_none_or(|volume| (level.volume - volume).abs() < SAME_VOLUME)
            && self.muted.is_none_or(|muted| level.muted == muted)
    }

    fn over(&self, level: Level) -> Level {
        Level {
            volume: self.volume.unwrap_or(level.volume),
            muted: self.muted.unwrap_or(level.muted),
        }
    }
}

async fn wpctl(args: &[String]) -> Result<(), tool::ToolError> {
    tool::run("wpctl", args).await
}

const TARGET_OBJECT: &str = "target.object";
const QUIETEST_SIDE_SHARE: f64 = 0.01;

fn app_of(read: &Read, node: u32) -> Option<&Endpoint> {
    read.streams
        .iter()
        .chain(&read.recordings)
        .find(|e| e.id == node)
}

fn first_channel_share(balance: f64) -> f64 {
    (1.0 - balance.max(0.0)).max(QUIETEST_SIDE_SHARE)
}

fn louder_side(app: &Endpoint) -> f64 {
    app.volume / first_channel_share(app.balance)
}

fn channel_volumes(louder: f64, balance: f64) -> String {
    let left = louder * (1.0 - balance.max(0.0));
    let right = louder * (1.0 + balance.min(0.0));
    format!(
        "{{ channelVolumes: [ {}, {} ] }}",
        left.powi(3),
        right.powi(3)
    )
}

async fn set_channels(node: u32, louder: f64, balance: f64) -> Result<(), tool::ToolError> {
    let props = channel_volumes(louder, balance);
    tool::run(
        "pw-cli",
        &["set-param".into(), node.to_string(), "Props".into(), props],
    )
    .await
}

fn kind_arg(args: &Value) -> Result<Kind, CmdError> {
    match args.get("kind").and_then(Value::as_str) {
        Some("sink") => Ok(Kind::Sink),
        Some("source") => Ok(Kind::Source),
        _ => Err(CmdError::bad_request("kind: \"sink\" or \"source\"".into())),
    }
}

fn default_of(read: &Read, kind: Kind) -> Result<u32, CmdError> {
    let default = match kind {
        Kind::Sink => read.default_sink,
        Kind::Source => read.default_source,
        Kind::Stream | Kind::Recording => None,
    };
    default.ok_or_else(|| {
        CmdError::not_found(match kind {
            Kind::Source => "there's no default input".into(),
            Kind::Sink | Kind::Stream | Kind::Recording => "there's no default output".into(),
        })
    })
}

fn target_node(read: &Read, args: &Value) -> Result<u32, CmdError> {
    match args.get("node").and_then(Value::as_u64) {
        Some(node) => {
            u32::try_from(node).map_err(|_| CmdError::bad_request("node: a node's id".into()))
        }
        None => default_of(read, kind_arg(args)?),
    }
}

fn name_of(read: &Read, node: u32) -> Option<&str> {
    read.sinks
        .iter()
        .chain(&read.sources)
        .find(|e| e.id == node)
        .map(|e| e.name.as_str())
}

fn level_of(read: &Read, node: u32) -> Level {
    let listed = [&read.sinks, &read.sources, &read.streams, &read.recordings]
        .into_iter()
        .flatten()
        .find(|e| e.id == node)
        .map(|e| Level {
            volume: e.volume,
            muted: e.muted,
        });
    listed.unwrap_or(if Some(node) == read.default_sink {
        read.level_sink
    } else if Some(node) == read.default_source {
        read.level_source
    } else {
        Level::default()
    })
}

fn wpctl_volume(node: u32, volume: f64) -> Vec<String> {
    vec!["set-volume".into(), node.to_string(), volume.to_string()]
}

fn wpctl_mute(node: u32, muted: bool) -> Vec<String> {
    vec![
        "set-mute".into(),
        node.to_string(),
        u8::from(muted).to_string(),
    ]
}

#[derive(Default)]
pub(super) struct Mixer {
    pending: HashMap<u32, Pending>,
}

impl Mixer {
    pub(super) fn read(&mut self, model: &Model) -> Read {
        let mut read = endpoints::read(model);
        self.overlay(&mut read, Instant::now());
        read
    }

    fn overlay(&mut self, read: &mut Read, now: Instant) {
        self.pending.retain(|node, pending| {
            pending.until > now && !pending.echoed_by(level_of(read, *node))
        });
        let shown = |pending: &HashMap<u32, Pending>, node: u32, level: Level| {
            pending.get(&node).map_or(level, |p| p.over(level))
        };
        for e in read
            .sinks
            .iter_mut()
            .chain(read.sources.iter_mut())
            .chain(read.streams.iter_mut())
            .chain(read.recordings.iter_mut())
        {
            let Level { volume, muted } = shown(
                &self.pending,
                e.id,
                Level {
                    volume: e.volume,
                    muted: e.muted,
                },
            );
            (e.volume, e.muted) = (volume, muted);
        }
        if let Some(sink) = read.default_sink {
            read.level_sink = shown(&self.pending, sink, read.level_sink);
        }
        if let Some(source) = read.default_source {
            read.level_source = shown(&self.pending, source, read.level_source);
        }
    }

    #[must_use]
    pub(super) fn muted(&self, model: &Model, node: u32) -> bool {
        let now = Instant::now();
        self.pending
            .get(&node)
            .filter(|pending| pending.until > now)
            .and_then(|pending| pending.muted)
            .unwrap_or_else(|| endpoints::muted(model, node))
    }

    pub(super) async fn mute_all(
        &mut self,
        nodes: &[u32],
        args: &Value,
    ) -> Result<Value, CmdError> {
        let muted = args
            .get("mute")
            .and_then(Value::as_bool)
            .ok_or_else(|| CmdError::bad_request("mute: true or false".into()))?;
        if nodes.is_empty() {
            return Err(CmdError::not_found("there's no default input".into()));
        }
        for &node in nodes {
            self.change(node, None, Some(muted)).await?;
        }
        Ok(json!({}))
    }

    #[must_use]
    pub(super) fn settles_at(&self) -> Option<Instant> {
        self.pending.values().map(|p| p.until).min()
    }

    pub(super) async fn command(
        &mut self,
        verb: &str,
        args: &Value,
        model: &Model,
        loudest: impl Fn(&str) -> f64,
    ) -> Result<Value, CmdError> {
        let read = self.read(model);
        match verb {
            "audio.set" => self.set(&read, args).await,
            "audio.toggle_mute" => {
                let node = default_of(&read, kind_arg(args)?)?;
                let muted = !level_of(&read, node).muted;
                self.change(node, None, Some(muted)).await
            }
            "audio.nudge" => {
                let node = default_of(&read, kind_arg(args)?)?;
                let by = args
                    .get("by")
                    .and_then(Value::as_f64)
                    .ok_or_else(|| CmdError::bad_request("by: a share of full volume".into()))?;
                let now = level_of(&read, node).volume;
                let top = name_of(&read, node).map_or(1.0, loudest).max(now);
                let volume = (now + by).clamp(0.0, top);
                self.change(node, Some(volume), None).await
            }
            "audio.default" => {
                let kind = kind_arg(args)?;
                let name = args
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or_else(|| CmdError::bad_request("name: a node's name".into()))?;
                let node = endpoints::node_named(model, kind, name)
                    .ok_or_else(|| CmdError::not_found(format!("no {name}")))?;
                wpctl(&["set-default".into(), node.to_string()]).await?;
                Ok(json!({}))
            }
            "audio.route" => Self::route(&read, args).await,
            "audio.balance" => Self::balance(&read, args).await,
            other => Err(CmdError::unknown(format!("no command {other}"))),
        }
    }

    async fn route(read: &Read, args: &Value) -> Result<Value, CmdError> {
        let node = target_node(read, args)?;
        app_of(read, node).ok_or_else(|| CmdError::not_found(format!("no app {node}")))?;
        let metadata = match args.get("to").and_then(Value::as_str) {
            Some(name) => vec![node.to_string(), TARGET_OBJECT.into(), name.into()],
            None => vec!["-d".into(), node.to_string(), TARGET_OBJECT.into()],
        };
        tool::run("pw-metadata", &metadata).await?;
        Ok(json!({}))
    }

    async fn balance(read: &Read, args: &Value) -> Result<Value, CmdError> {
        let node = target_node(read, args)?;
        let app =
            app_of(read, node).ok_or_else(|| CmdError::not_found(format!("no app {node}")))?;
        let balance = args
            .get("balance")
            .and_then(Value::as_f64)
            .ok_or_else(|| CmdError::bad_request("balance: -1 (left) to 1 (right)".into()))?
            .clamp(-1.0, 1.0);
        set_channels(node, louder_side(app), balance).await?;
        Ok(json!({}))
    }

    async fn set(&mut self, read: &Read, args: &Value) -> Result<Value, CmdError> {
        let node = target_node(read, args)?;
        let volume = args
            .get("volume")
            .and_then(Value::as_f64)
            .map(|v| v.max(0.0));
        let muted = args.get("mute").and_then(Value::as_bool);
        if volume.is_none() && muted.is_none() {
            return Err(CmdError::bad_request("volume or mute".into()));
        }
        let panned = app_of(read, node).filter(|app| app.balance.abs() > SAME_VOLUME);
        if let (Some(app), Some(volume)) = (panned, volume) {
            let louder = volume / first_channel_share(app.balance);
            set_channels(node, louder, app.balance).await?;
            if let Some(muted) = muted {
                wpctl(&wpctl_mute(node, muted)).await?;
            }
            return Ok(self.hold(node, Some(volume), muted));
        }
        self.change(node, volume, muted).await
    }

    pub(super) async fn cap(
        &mut self,
        model: &Model,
        device: &str,
        loudest: f64,
    ) -> Result<(), CmdError> {
        let read = self.read(model);
        let over = read
            .sinks
            .iter()
            .find(|e| e.name == device && e.volume > loudest)
            .map(|e| e.id);
        if let Some(node) = over {
            self.change(node, Some(loudest), None).await?;
        }
        Ok(())
    }

    async fn change(
        &mut self,
        node: u32,
        volume: Option<f64>,
        muted: Option<bool>,
    ) -> Result<Value, CmdError> {
        if let Some(volume) = volume {
            wpctl(&wpctl_volume(node, volume)).await?;
        }
        if let Some(muted) = muted {
            wpctl(&wpctl_mute(node, muted)).await?;
        }
        Ok(self.hold(node, volume, muted))
    }

    fn hold(&mut self, node: u32, volume: Option<f64>, muted: Option<bool>) -> Value {
        let until = Instant::now() + ECHO_WAIT;
        let pending = self.pending.entry(node).or_insert(Pending {
            volume: None,
            muted: None,
            until,
        });
        pending.volume = volume.or(pending.volume);
        pending.muted = muted.or(pending.muted);
        pending.until = until;
        json!({})
    }
}

#[must_use]
pub(super) fn is_mixer_verb(verb: &str) -> bool {
    matches!(
        verb,
        "audio.set"
            | "audio.toggle_mute"
            | "audio.nudge"
            | "audio.default"
            | "audio.route"
            | "audio.balance"
            | MUTE_MICROPHONES
    )
}
