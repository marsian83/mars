use std::ffi::{CStr, CString, OsStr};
use std::os::unix::ffi::{OsStrExt, OsStringExt};

use serde_json::Value;

use crate::util::helper_child::Request;
use crate::util::libarchive::Libarchive;
use crate::util::wire_path::path_from_wire;

mod extraction;
mod listing;
mod refusal;

use extraction::extracted;
use listing::listed;

pub(super) use extraction::Picks;
pub(super) use listing::shown_names;
pub(super) use refusal::{Refusal, refusal, tool_refusal};

fn answered(request: Request, outcome: Result<Value, Refusal>) {
    match outcome {
        Ok(body) => request.done(body),
        Err(refused) => request.fail(refused.code, &refused.msg),
    }
}

fn archive_arg(args: &Value) -> Result<CString, Refusal> {
    path_from_wire(&args["archive"])
        .and_then(|path| CString::new(path.into_os_string().into_vec()).ok())
        .ok_or_else(|| refusal("bad_request", "archive: a path"))
}

fn password_arg(args: &Value) -> Option<CString> {
    args["password"]
        .as_str()
        .and_then(|text| CString::new(text).ok())
}

fn loaded() -> Result<Libarchive, Refusal> {
    Libarchive::load().map_err(|error| refusal("missing", error.to_string()))
}

pub(crate) fn list(request: Request) {
    let outcome = listed(&request);
    answered(request, outcome);
}

fn size_of(archive: &CStr) -> u64 {
    std::fs::metadata(OsStr::from_bytes(archive.to_bytes())).map_or(0, |meta| meta.len())
}

pub(crate) fn extract(request: Request) {
    let outcome = extracted(&request);
    answered(request, outcome);
}
