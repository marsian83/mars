use std::fs;
use std::io;
use std::path::PathBuf;

use serde_json::Value;
use serde_json::json;

use super::catalog::Feature;
use super::catalog::instance_of;
use super::catalog::instance_unit;
use super::off_list::OffList;
use super::off_list::instance_id;
use super::off_list::split_instance;
use super::user_units::UserUnits;
use crate::hub::Hub;
use crate::mailbox::CmdError;
use crate::modules::spawn;
use crate::util::remove_if_present;

const MODULE_OFF_SUFFIX: &str = "-off";
const SWITCHED_SUFFIX: &str = ".switched";
const RUNTIME_FOLDER: &str = "mars";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SwitchRequest {
    pub id: String,
    pub on: bool,
    pub with_dependents: bool,
}

impl SwitchRequest {
    pub(super) fn from_args(args: &Value) -> Result<SwitchRequest, CmdError> {
        let id = args
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty());
        let on = args.get("on").and_then(Value::as_bool);
        let (Some(id), Some(on)) = (id, on) else {
            return Err(CmdError::bad_request(
                "id: a feature, and on: true or false".into(),
            ));
        };
        Ok(SwitchRequest {
            id: id.to_string(),
            on,
            with_dependents: args.get("with_dependents").and_then(Value::as_bool) == Some(true),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Plan {
    pub turn_off: Vec<String>,
    pub turn_on: Vec<String>,
}

pub(super) fn plan(
    features: &[Feature],
    off: &OffList,
    request: &SwitchRequest,
) -> Result<Plan, CmdError> {
    let (feature_id, _) = split_instance(&request.id);
    let feature = find(features, feature_id)?;
    if !feature.switch {
        return Err(CmdError::bad_request(format!(
            "{} has no switch",
            feature.name
        )));
    }
    if request.on {
        if request.id != feature_id && off.is_off(feature_id) {
            return Err(CmdError::unavailable(format!("{} is off", feature.name)));
        }
        let mut turn_on = requirements(features, off, feature_id);
        turn_on.reverse();
        turn_on.push(request.id.clone());
        return Ok(Plan {
            turn_off: Vec::new(),
            turn_on,
        });
    }
    let dependents = if request.id == feature_id {
        dependents(features, off, feature_id)
    } else {
        Vec::new()
    };
    if !dependents.is_empty() && !request.with_dependents {
        return Err(
            CmdError::new("required", format!("{} is needed by others", feature.name))
                .with_detail(json!({"dependents": dependents})),
        );
    }
    let mut turn_off = dependents;
    turn_off.push(request.id.clone());
    Ok(Plan {
        turn_off,
        turn_on: Vec::new(),
    })
}

fn find<'catalog>(features: &'catalog [Feature], id: &str) -> Result<&'catalog Feature, CmdError> {
    features
        .iter()
        .find(|feature| feature.id == id)
        .ok_or_else(|| CmdError::not_found(format!("no feature {id}")))
}

fn requirements(features: &[Feature], off: &OffList, id: &str) -> Vec<String> {
    let mut needed = Vec::new();
    let mut waiting = vec![id.to_string()];
    while let Some(next) = waiting.pop() {
        let Some(feature) = features.iter().find(|feature| feature.id == next) else {
            continue;
        };
        for required in &feature.requires {
            if off.is_off(required) && !needed.contains(required) {
                needed.push(required.clone());
                waiting.push(required.clone());
            }
        }
    }
    needed
}

fn dependents(features: &[Feature], off: &OffList, id: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut waiting = vec![id.to_string()];
    while let Some(next) = waiting.pop() {
        for feature in features {
            let depends = feature.requires.contains(&next) && !off.is_off(&feature.id);
            if depends && feature.id != id && !found.contains(&feature.id) {
                found.push(feature.id.clone());
                waiting.push(feature.id.clone());
            }
        }
    }
    found
}

pub(super) struct Switcher<'switch> {
    pub features: &'switch [Feature],
    pub units: &'switch UserUnits,
    pub hub: &'switch Hub,
}

impl Switcher<'_> {
    pub(super) async fn turn_off(&self, off: &mut OffList, id: &str) -> Result<(), CmdError> {
        off.set(id, false);
        let (feature_id, instance) = split_instance(id);
        let feature = find(self.features, feature_id)?;
        if let Some(instance) = instance {
            let unit = feature
                .instance_template()
                .and_then(|template| instance_unit(template, instance))
                .ok_or_else(|| {
                    CmdError::bad_request(format!("{} has no accounts", feature.name))
                })?;
            return self
                .units
                .disable_now(&[unit])
                .await
                .map_err(|error| failed(&error));
        }
        let mut units: Vec<String> = Vec::new();
        for pattern in &feature.units {
            match feature
                .instance_template()
                .filter(|template| template == pattern)
            {
                Some(template) => {
                    let running = self
                        .units
                        .loaded_matching(template)
                        .await
                        .map_err(|error| failed(&error))?;
                    for unit in running {
                        if let Some(instance) = instance_of(template, &unit) {
                            off.set(&instance_id(&feature.id, instance), false);
                            units.push(unit);
                        }
                    }
                }
                None => units.push(pattern.clone()),
            }
        }
        self.units
            .disable_now(&units)
            .await
            .map_err(|error| failed(&error))?;
        if let Some(slice) = feature.slice.as_ref().filter(|_| !feature.start.is_empty()) {
            self.units
                .stop(slice)
                .await
                .map_err(|error| failed(&error))?;
        }
        for module in &feature.core_modules {
            let changed = mark_module_off(module)
                .map_err(|error| CmdError::new("failed", error.to_string()))?;
            if changed {
                self.tell_switched(module);
            }
        }
        Ok(())
    }

    pub(super) async fn turn_on(&self, off: &mut OffList, id: &str) -> Result<(), CmdError> {
        off.set(id, true);
        let (feature_id, instance) = split_instance(id);
        let feature = find(self.features, feature_id)?;
        let template = feature.instance_template();
        if let Some(instance) = instance {
            let unit = template
                .and_then(|template| instance_unit(template, instance))
                .ok_or_else(|| {
                    CmdError::bad_request(format!("{} has no accounts", feature.name))
                })?;
            return self
                .units
                .enable_now(&[unit])
                .await
                .map_err(|error| failed(&error));
        }
        let mut units: Vec<String> = feature
            .units
            .iter()
            .filter(|unit| Some(unit.as_str()) != template)
            .cloned()
            .collect();
        if let Some(template) = template {
            for instance in off.instances_off(&feature.id) {
                off.set(&instance_id(&feature.id, &instance), true);
                units.extend(instance_unit(template, &instance));
            }
        }
        self.units
            .enable_now(&units)
            .await
            .map_err(|error| failed(&error))?;
        for command in &feature.start {
            let argv: Vec<&str> = command.split_whitespace().collect();
            spawn::start_in_background(&argv, feature.slice.as_deref()).await?;
        }
        for module in &feature.core_modules {
            let changed = mark_module_on(module)
                .map_err(|error| CmdError::new("failed", error.to_string()))?;
            if changed {
                self.tell_switched(module);
            }
        }
        Ok(())
    }

    fn tell_switched(&self, module: &str) {
        self.hub
            .tell(module, &format!("{module}{SWITCHED_SUFFIX}"), json!({}));
    }
}

fn failed(error: &zbus::Error) -> CmdError {
    CmdError::new("failed", error.to_string())
}

#[must_use]
pub(super) fn module_off_file(module: &str) -> PathBuf {
    mars_core_proto::paths::runtime_dir()
        .join(RUNTIME_FOLDER)
        .join(format!("{module}{MODULE_OFF_SUFFIX}"))
}

pub(super) fn mark_module_off(module: &str) -> io::Result<bool> {
    let file = module_off_file(module);
    if file.exists() {
        return Ok(false);
    }
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(file, "").map(|()| true)
}

fn mark_module_on(module: &str) -> io::Result<bool> {
    let file = module_off_file(module);
    if !file.exists() {
        return Ok(false);
    }
    remove_if_present(&file).map(|()| true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feature(id: &str, requires: &[&str]) -> Feature {
        Feature {
            id: id.into(),
            name: id.into(),
            requires: requires.iter().map(ToString::to_string).collect(),
            switch: true,
            ..Feature::default()
        }
    }

    fn catalog() -> Vec<Feature> {
        vec![
            feature("microphone", &[]),
            feature("dictation", &["microphone"]),
            feature("captions", &["dictation"]),
            Feature {
                switch: false,
                ..feature("power", &[])
            },
        ]
    }

    fn request(id: &str, on: bool, with_dependents: bool) -> SwitchRequest {
        SwitchRequest {
            id: id.into(),
            on,
            with_dependents,
        }
    }

    #[test]
    fn turning_off_a_needed_feature_names_its_dependents_first() {
        let refused = plan(
            &catalog(),
            &OffList::default(),
            &request("microphone", false, false),
        )
        .unwrap_err();
        assert_eq!(refused.code, "required");
        assert_eq!(
            refused.detail.unwrap()["dependents"],
            json!(["dictation", "captions"])
        );
        let asked = plan(
            &catalog(),
            &OffList::default(),
            &request("microphone", false, true),
        )
        .unwrap();
        assert_eq!(asked.turn_off, ["dictation", "captions", "microphone"]);
    }

    #[test]
    fn turning_on_brings_up_what_it_needs() {
        let mut off = OffList::default();
        off.set("microphone", false);
        off.set("dictation", false);
        let asked = plan(&catalog(), &off, &request("captions", true, false)).unwrap();
        assert_eq!(asked.turn_on, ["microphone", "dictation", "captions"]);
    }

    #[test]
    fn an_account_comes_on_only_while_its_feature_is_on() {
        let mut off = OffList::default();
        off.set("captions/home", false);
        let account_on = request("captions/home", true, false);
        let asked = plan(&catalog(), &off, &account_on).unwrap();
        assert_eq!(asked.turn_on, ["captions/home"]);
        off.set("captions", false);
        let refused = plan(&catalog(), &off, &account_on).unwrap_err();
        assert_eq!(refused.code, "unavailable");
    }

    #[test]
    fn features_without_a_switch_or_in_no_catalog_refuse() {
        let off = OffList::default();
        assert_eq!(
            plan(&catalog(), &off, &request("power", false, false))
                .unwrap_err()
                .code,
            "bad_request"
        );
        assert_eq!(
            plan(&catalog(), &off, &request("teleport", true, false))
                .unwrap_err()
                .code,
            "not_found"
        );
        assert_eq!(
            plan(&catalog(), &off, &request("dictation", false, false))
                .unwrap_err()
                .code,
            "required"
        );
    }
}
