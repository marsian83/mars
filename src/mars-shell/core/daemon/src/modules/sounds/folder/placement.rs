use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use super::super::catalog::{CONVERTED_EXTENSION, FREEDESKTOP, Remote, Source};
use super::super::choice::Effective;
use super::super::events::EventId;
use super::super::fetching;
use super::slot::Slot;
use super::{PLACEMENT_FILE, VARIANTS};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Placed {
    pub key: String,
    pub file: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Placement(pub(super) BTreeMap<Slot, Placed>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Missing {
    pub slot: Slot,
    pub theme: String,
    pub remote: Remote,
}

struct Wanted<'effective> {
    slot: Slot,
    theme: &'effective str,
    source: &'effective Source,
}

fn installed_extension(path: &Path) -> &str {
    path.extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or(CONVERTED_EXTENSION)
}

fn wanted_slots(effective: &Effective) -> Vec<Wanted<'_>> {
    let mut wanted = Vec::new();
    for (event, chosen) in &effective.0 {
        let theme = chosen.theme.as_str();
        wanted.push(Wanted {
            slot: Slot::Main(*event),
            theme,
            source: &chosen.source,
        });
        for (cut, source) in chosen.variants.iter().flat_map(|cuts| cuts.entries()) {
            wanted.push(Wanted {
                slot: Slot::Variant(*event, cut),
                theme,
                source,
            });
        }
    }
    wanted
}

fn placed_for(wanted: &Wanted<'_>) -> Option<Placed> {
    let stem = wanted.slot.stem();
    match (wanted.slot, wanted.source) {
        (Slot::Main(_), Source::Installed(_)) if wanted.theme == FREEDESKTOP => None,
        (Slot::Variant(..), Source::Installed(_)) => None,
        (Slot::Main(_), Source::Installed(path)) => Some(Placed {
            key: path.display().to_string(),
            file: format!("{stem}.{}", installed_extension(path)),
        }),
        (_, Source::Remote(remote)) => Some(Placed {
            key: remote.key(),
            file: format!("{stem}.{}", remote.extension()),
        }),
    }
}

fn placed_from(listed: &Value) -> Option<Placed> {
    Some(Placed {
        key: listed.get("key")?.as_str()?.to_string(),
        file: listed.get("file")?.as_str()?.to_string(),
    })
}

fn variants_listed(listed: &Map<String, Value>) -> Vec<(Slot, Placed)> {
    let Some(Value::Object(events)) = listed.get(VARIANTS) else {
        return Vec::new();
    };
    let mut placed = Vec::new();
    for (event, cuts) in events {
        let (Some(event), Some(cuts)) = (EventId::known(event), cuts.as_object()) else {
            continue;
        };
        for (cut, listed) in cuts {
            if let (Ok(cut), Some(file)) = (cut.parse(), placed_from(listed)) {
                placed.push((Slot::Variant(event, cut), file));
            }
        }
    }
    placed
}

impl Placement {
    #[must_use]
    pub(crate) fn read(folder: &Path) -> Placement {
        let path = folder.join(PLACEMENT_FILE);
        let Ok(text) = fs::read_to_string(&path) else {
            return Placement::default();
        };
        let Ok(Value::Object(listed)) = serde_json::from_str::<Value>(&text) else {
            log::warn!(
                "{}: not a JSON object; every sound is fetched again",
                path.display()
            );
            return Placement::default();
        };
        let mains = listed.iter().filter_map(|(event, placed)| {
            Some((Slot::Main(EventId::known(event)?), placed_from(placed)?))
        });
        let placed = mains.chain(variants_listed(&listed)).collect();
        Placement(placed)
    }

    pub(super) fn as_json(&self) -> Value {
        let mut listed = Map::new();
        let mut variants: Map<String, Value> = Map::new();
        for (slot, placed) in &self.0 {
            let described = json!({"key": placed.key, "file": placed.file});
            match slot {
                Slot::Main(event) => {
                    listed.insert(event.to_string(), described);
                }
                Slot::Variant(event, cut) => {
                    let cuts = variants
                        .entry(event.to_string())
                        .or_insert_with(|| json!({}));
                    cuts[cut.to_string()] = described;
                }
            }
        }
        if !variants.is_empty() {
            listed.insert(VARIANTS.into(), Value::Object(variants));
        }
        Value::Object(listed)
    }

    #[must_use]
    pub(crate) fn file_to_play(
        &self,
        folder: &Path,
        slot: Slot,
        source: &Source,
    ) -> Option<PathBuf> {
        match source {
            Source::Installed(path) => Some(path.clone()),
            Source::Remote(remote) => {
                let placed = self
                    .0
                    .get(&slot)
                    .filter(|placed| placed.key == remote.key())?;
                Some(slot.dir(folder).join(&placed.file))
            }
        }
    }

    #[must_use]
    pub(crate) fn to_fetch(&self, effective: &Effective) -> Vec<Missing> {
        wanted_slots(effective)
            .into_iter()
            .filter_map(|wanted| match wanted.source {
                Source::Remote(remote) => Some((wanted.slot, wanted.theme, remote)),
                Source::Installed(_) => None,
            })
            .filter(|(slot, _, remote)| {
                self.0
                    .get(slot)
                    .is_none_or(|placed| placed.key != remote.key())
            })
            .map(|(slot, theme, remote)| Missing {
                slot,
                theme: theme.to_string(),
                remote: remote.clone(),
            })
            .collect()
    }

    pub(super) fn after(effective: &Effective) -> Placement {
        let placed = wanted_slots(effective)
            .iter()
            .filter_map(|wanted| Some((wanted.slot, placed_for(wanted)?)))
            .collect();
        Placement(placed)
    }

    pub(super) fn sounding(&self, folder: &Path) -> Placement {
        let sounding = self
            .0
            .iter()
            .filter(|(slot, placed)| {
                let file = slot.dir(folder).join(&placed.file);
                let sounds = fetching::looks_like_sound(&file);
                if !sounds {
                    log::info!("{} isn't a sound file; fetching it again", file.display());
                }
                sounds
            })
            .map(|(slot, placed)| (*slot, placed.clone()))
            .collect();
        Placement(sounding)
    }
}
