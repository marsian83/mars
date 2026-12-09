use std::process::Output;

use serde_json::{Value, json};
use tokio::process::Command;

use crate::mailbox::CmdError;

const MARS_UNDO: &str = "/usr/lib/mars-undo/mars-undo";
const UNDO_TO: &str = "undo-to";
const CANCEL_UNIT: &str = "mars-undo-cancel.service";
const MARS_UNDO_SAYS: &str = "mars-undo: ";
const PKEXEC_DISMISSED: [i32; 2] = [126, 127];
const REFUSED_EXIT: i32 = 3;
const FAILED: &str = "failed";
const REFUSED: &str = "refused";
const NOT_UNDONE: &str = "The updates weren't undone.";
const NOT_CANCELLED: &str = "The undo wasn't called off.";
const NOT_ALLOWED: &str = "The updates weren't undone: not allowed.";

pub(super) fn point_number(args: &Value) -> Result<u64, CmdError> {
    args.get("n")
        .and_then(Value::as_u64)
        .filter(|n| *n > 0)
        .ok_or_else(|| CmdError::bad_request("n: an undo point's number".to_string()))
}

pub(super) async fn undo_to(n: u64) -> Result<Value, CmdError> {
    let out = Command::new("pkexec")
        .arg(MARS_UNDO)
        .arg(UNDO_TO)
        .arg(n.to_string())
        .output()
        .await
        .map_err(|error| CmdError::new(FAILED, format!("pkexec didn't start: {error}")))?;
    match out.status.code() {
        Some(0) => Ok(json!({})),
        Some(code) if PKEXEC_DISMISSED.contains(&code) => {
            Err(CmdError::canceled(NOT_ALLOWED.to_string()))
        }
        Some(REFUSED_EXIT) => Err(said_or(&out, REFUSED, NOT_UNDONE)),
        _ => Err(said_or(&out, FAILED, NOT_UNDONE)),
    }
}

pub(super) async fn cancel() -> Result<Value, CmdError> {
    let out = Command::new("systemctl")
        .args(["start", "--no-ask-password", CANCEL_UNIT])
        .output()
        .await
        .map_err(|error| CmdError::new(FAILED, format!("systemctl didn't start: {error}")))?;
    if out.status.success() {
        return Ok(json!({}));
    }
    Err(said_or(&out, FAILED, NOT_CANCELLED))
}

fn said_or(out: &Output, code: &'static str, outcome: &str) -> CmdError {
    let said = String::from_utf8_lossy(&out.stderr);
    let last_line = said
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .map(|line| line.strip_prefix(MARS_UNDO_SAYS).unwrap_or(line));
    match last_line {
        Some(line) => CmdError::new(code, line.to_string()),
        None => CmdError::new(code, outcome.to_string()),
    }
}
