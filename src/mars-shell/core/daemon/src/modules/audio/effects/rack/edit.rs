use serde_json::Value;
use thiserror::Error;

use super::Stage;
use super::ranges::clamp_numbers;
use super::stages::starting_stage;

#[derive(Debug, Error)]
pub(crate) enum EditError {
    #[error("nothing at {0}")]
    NoSuchPath(String),
    #[error("{0} isn't a list")]
    NotAList(String),
    #[error("no effect {0}")]
    UnknownKind(String),
    #[error("that doesn't make an effect: {0}")]
    Invalid(String),
}

fn split_last(path: &str) -> Result<(&str, &str), EditError> {
    path.rsplit_once('/')
        .ok_or_else(|| EditError::NoSuchPath(path.into()))
}

fn list_at<'rack>(rack: &'rack mut Value, path: &str) -> Result<&'rack mut Vec<Value>, EditError> {
    rack.pointer_mut(path)
        .ok_or_else(|| EditError::NoSuchPath(path.into()))?
        .as_array_mut()
        .ok_or_else(|| EditError::NotAList(path.into()))
}

fn index_in(
    list: &[Value],
    segment: &str,
    path: &str,
    end_allowed: bool,
) -> Result<usize, EditError> {
    if end_allowed && segment == "-" {
        return Ok(list.len());
    }
    let limit = list.len() + usize::from(end_allowed);
    segment
        .parse::<usize>()
        .ok()
        .filter(|&index| index < limit)
        .ok_or_else(|| EditError::NoSuchPath(path.into()))
}

pub(super) fn checked(mut rack: Value) -> Result<Vec<Stage>, EditError> {
    if let Value::Array(stages) = &mut rack {
        for stage in stages {
            let kind = stage["kind"].as_str().unwrap_or_default().to_string();
            clamp_numbers(&kind, stage);
        }
    }
    let mut stages: Vec<Stage> =
        serde_json::from_value(rack).map_err(|e| EditError::Invalid(e.to_string()))?;
    for stage in &mut stages {
        stage.effect.keep_crossovers_apart();
    }
    Ok(stages)
}

pub(super) fn as_value(rack: &[Stage]) -> Value {
    serde_json::to_value(rack).expect("a rack is plain numbers, strings and lists")
}

pub(crate) fn set(rack: &[Stage], path: &str, value: Value) -> Result<Vec<Stage>, EditError> {
    let value = match split_last(path)? {
        ("", _) => stage_from(value)?,
        _ => value,
    };
    let mut edited = as_value(rack);
    *edited
        .pointer_mut(path)
        .ok_or_else(|| EditError::NoSuchPath(path.into()))? = value;
    checked(edited)
}

pub(crate) fn insert(rack: &[Stage], path: &str, value: Value) -> Result<Vec<Stage>, EditError> {
    let (parent, segment) = split_last(path)?;
    let value = if parent.is_empty() {
        stage_from(value)?
    } else {
        value
    };
    let mut edited = as_value(rack);
    let list = list_at(&mut edited, parent)?;
    let index = index_in(list, segment, path, true)?;
    list.insert(index, value);
    checked(edited)
}

fn stage_from(value: Value) -> Result<Value, EditError> {
    let kind = value["kind"].as_str().unwrap_or_default();
    let mut stage = starting_stage(kind).ok_or_else(|| EditError::UnknownKind(kind.into()))?;
    if let (Value::Object(base), Value::Object(given)) = (&mut stage, value) {
        base.extend(given);
    }
    Ok(stage)
}

pub(crate) fn remove(rack: &[Stage], path: &str) -> Result<Vec<Stage>, EditError> {
    let (parent, segment) = split_last(path)?;
    let mut edited = as_value(rack);
    let list = list_at(&mut edited, parent)?;
    let index = index_in(list, segment, path, false)?;
    list.remove(index);
    checked(edited)
}

pub(crate) fn reorder(rack: &[Stage], from: usize, to: usize) -> Result<Vec<Stage>, EditError> {
    if from >= rack.len() || to >= rack.len() {
        return Err(EditError::NoSuchPath(format!("/{from}")));
    }
    let mut moved = rack.to_vec();
    let stage = moved.remove(from);
    moved.insert(to, stage);
    Ok(moved)
}
