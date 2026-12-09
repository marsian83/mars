use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::PathBuf;

use mars_core_proto::Kind;
use serde_json::{Value, json};
use thiserror::Error;
use toml_edit::{DocumentMut, TomlError};

use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::modules::theme::schemes;
use crate::modules::theme::settings_file::{CORNERS, Entry};
use crate::modules::theme::trial::{Mode, SettingsFiles};

const TOPIC: &str = "corners";
const DEFAULTS_FILE: &str = "corners.toml";
const SHAPE: &str = "power";
const LARGEST_PX: i64 = 64;

type Sizes = BTreeMap<String, i64>;

pub(super) struct Corners;

impl Module for Corners {
    fn id(&self) -> &'static str {
        "corners"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(TOPIC.into(), Kind::State)]
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let files = SettingsFiles::of(&ctx.opts.dir);
            let shown = tokio::task::spawn_blocking({
                let files = files.clone();
                move || shown_sizes(&files)
            })
            .await?;
            ctx.state(TOPIC, json!(shown));
            loop {
                let cmd = ctx.cmd().await;
                match cmd.verb.as_str() {
                    "corners.set" => set(&ctx, &files, cmd).await,
                    verb => cmd
                        .reply
                        .err(CmdError::unknown(format!("no command {verb}"))),
                }
            }
        })
    }
}

#[derive(Debug, Error)]
enum DefaultsError {
    #[error("no theme folder in MARS_PREFIX's share/mars")]
    NoThemeFolder,
    #[error("{}: {source}", path.display())]
    Unreadable { path: PathBuf, source: io::Error },
    #[error("{} isn't TOML: {source}", path.display())]
    Broken { path: PathBuf, source: TomlError },
}

fn defaults() -> Result<Sizes, DefaultsError> {
    let path = schemes::source_dir()
        .ok_or(DefaultsError::NoThemeFolder)?
        .join(DEFAULTS_FILE);
    let text = fs::read_to_string(&path).map_err(|source| DefaultsError::Unreadable {
        path: path.clone(),
        source,
    })?;
    let document: DocumentMut = text
        .parse()
        .map_err(|source| DefaultsError::Broken { path, source })?;
    Ok(sizes_in(&document))
}

fn sizes_in(document: &DocumentMut) -> Sizes {
    document
        .iter()
        .filter(|(name, _)| *name != SHAPE)
        .filter_map(|(name, item)| Some((name.to_string(), item.as_integer()?)))
        .collect()
}

#[must_use]
fn in_effect(defaults: &Sizes, chosen: &Sizes) -> Sizes {
    defaults
        .iter()
        .map(|(name, default)| (name.clone(), *chosen.get(name).unwrap_or(default)))
        .collect()
}

fn shown_sizes(files: &SettingsFiles) -> Sizes {
    let defaults = defaults()
        .inspect_err(|error| log::warn!("{error}"))
        .unwrap_or_default();
    in_effect(&defaults, &files.in_effect_or_default().corners)
}

fn changes<'args>(
    defaults: &Sizes,
    args: &'args Value,
) -> Result<Vec<(&'args str, Entry)>, CmdError> {
    let names = || defaults.keys().cloned().collect::<Vec<_>>().join(", ");
    let asked = args
        .as_object()
        .filter(|asked| !asked.is_empty())
        .ok_or_else(|| CmdError::bad_request(format!("name a corner: {}", names())))?;
    asked
        .iter()
        .map(|(name, value)| {
            if !defaults.contains_key(name) {
                return Err(CmdError::bad_request(format!(
                    "no corner {name} (one of {})",
                    names()
                )));
            }
            if value.is_null() {
                return Ok((name.as_str(), Entry::Absent));
            }
            value
                .as_i64()
                .filter(|px| (0..=LARGEST_PX).contains(px))
                .map(|px| (name.as_str(), Entry::Integer(px)))
                .ok_or_else(|| {
                    CmdError::bad_request(format!(
                        "{name}: whole pixels from 0 to {LARGEST_PX}, or null for the default"
                    ))
                })
        })
        .collect()
}

fn written(files: &SettingsFiles, args: &Value) -> Result<Sizes, CmdError> {
    let failed = |error: &dyn std::error::Error| CmdError::new("failed", error.to_string());
    let defaults = defaults().map_err(|error| failed(&error))?;
    let entries = changes(&defaults, args)?;
    let settings = files
        .written(Mode::Save, CORNERS, &entries)
        .map_err(|error| failed(&error))?;
    Ok(in_effect(&defaults, &settings.corners))
}

async fn set(ctx: &Ctx, files: &SettingsFiles, cmd: Cmd) {
    let shown = match ctx.acting() {
        Ok(()) => {
            let files = files.clone();
            let args = cmd.args.clone();
            tokio::task::spawn_blocking(move || written(&files, &args))
                .await
                .unwrap_or_else(|error| Err(CmdError::new("internal", error.to_string())))
        }
        Err(error) => Err(error),
    };
    if let Ok(shown) = &shown {
        ctx.state(TOPIC, json!(shown));
        ctx.hub.tell("theme", "theme.apply", json!({}));
    }
    cmd.reply.send(shown.map(|_| json!({})));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> Sizes {
        sizes_in(&"power = 4\nwindow = 12\ncard = 24\n".parse().unwrap())
    }

    #[test]
    fn the_shape_is_not_a_size() {
        assert_eq!(
            defaults(),
            Sizes::from([("card".into(), 24), ("window".into(), 12)])
        );
    }

    #[test]
    fn a_chosen_size_replaces_its_default_and_unknown_ones_are_dropped() {
        let chosen = Sizes::from([("card".into(), 36), ("gone".into(), 3)]);
        assert_eq!(
            in_effect(&defaults(), &chosen),
            Sizes::from([("card".into(), 36), ("window".into(), 12)])
        );
    }

    #[test]
    fn a_change_is_whole_pixels_in_range_or_null_for_the_default() {
        let args = json!({"card": 36, "window": null});
        assert_eq!(
            changes(&defaults(), &args).unwrap(),
            [("card", Entry::Integer(36)), ("window", Entry::Absent)]
        );
        for wrong in [
            json!({}),
            json!({"gone": 4}),
            json!({"card": 2.5}),
            json!({"card": -1}),
            json!({"card": LARGEST_PX + 1}),
            json!({"card": "36"}),
        ] {
            assert_eq!(
                changes(&defaults(), &wrong).unwrap_err().code,
                "bad_request",
                "{wrong}"
            );
        }
    }
}
