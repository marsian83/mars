mod archive;
#[cfg(test)]
mod tests;

use std::io;
use std::path::Path;
use std::time::Duration;

use rustix::process::{self, Resource, Rlimit};
use serde_json::{Value, json};
use thiserror::Error;

use crate::util::helper::{Helper, HelperError, Program};
use crate::util::helper_child::Request;
use crate::util::wire_path::{path_from_wire, wire_path};

pub const STAGE_POINTER: &str = "pointer.stage";
const IMPORT_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_DATA_BYTES: u64 = 384 * 1024 * 1024;
const MAX_CPU: Duration = Duration::from_secs(10);

#[derive(Debug, Error)]
pub(super) enum ImportError {
    #[error("Couldn't import the pointer theme. {0}")]
    Helper(#[from] HelperError),
    #[error("The pointer theme has no name.")]
    NoName,
}

struct Import(Helper);

impl Drop for Import {
    fn drop(&mut self) {
        self.0.kill();
    }
}

pub(super) async fn stage(archive: &Path, target: &Path) -> Result<String, ImportError> {
    let program = if cfg!(test) {
        Program::TestBinary
    } else {
        Program::Core
    };
    let child = Import(Helper::spawn(program, Duration::ZERO)?);
    let args = json!({"archive": wire_path(archive), "target": wire_path(target)});
    let name = child
        .0
        .call(STAGE_POINTER, args)?
        .answer_within(IMPORT_TIMEOUT)
        .await?;
    match name {
        Value::String(name) => Ok(name),
        _ => Err(ImportError::NoName),
    }
}

pub fn stage_pointer(request: Request) {
    let Some(archive) = path_from_wire(&request.args["archive"]) else {
        return request.fail("bad_request", "Choose a pointer theme archive.");
    };
    let Some(target) = path_from_wire(&request.args["target"]) else {
        return request.fail("bad_request", "Missing pointer theme folder.");
    };
    if let Err(error) =
        limit(Resource::Data, MAX_DATA_BYTES).and_then(|()| limit(Resource::Cpu, MAX_CPU.as_secs()))
    {
        return request.fail("failed", &format!("Limiting archive reads failed. {error}"));
    }
    match archive::unpack(&archive, &target) {
        Ok(name) => request.done(Value::String(name)),
        Err(error) => request.fail("failed", &error.to_string()),
    }
}

fn limit(resource: Resource, cap: u64) -> io::Result<()> {
    let limits = process::getrlimit(resource);
    let maximum = Some(limits.maximum.map_or(cap, |hard| hard.min(cap)));
    let current = Some(limits.current.map_or(cap, |soft| soft.min(cap)));
    process::setrlimit(resource, Rlimit { current, maximum })?;
    Ok(())
}
