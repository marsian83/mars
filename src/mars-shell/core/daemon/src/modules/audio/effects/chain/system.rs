use std::fs;
use std::io;
use std::path::Path;
use std::process;

use super::super::super::tool::{self, ToolError};
use super::super::graph;
use super::ChainError;

const FILTERS_METADATA: &str = "filters";
pub(super) const SWITCHED_OFF: &str = "filter.smart.disabled";
const AIMED_AT: &str = "filter.smart.target";

pub(super) fn write_atomically(path: &Path, text: &str) -> Result<(), ChainError> {
    let failed = |source| ChainError::Write {
        path: path.to_path_buf(),
        source,
    };
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(failed)?;
    }
    let temporary = path.with_extension(format!("{}.tmp", process::id()));
    fs::write(&temporary, text).map_err(failed)?;
    fs::rename(&temporary, path).map_err(failed)
}

pub(super) fn remove_conf(path: &Path) -> Result<(), ChainError> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(ChainError::Write {
            path: path.to_path_buf(),
            source: e,
        }),
        _ => Ok(()),
    }
}

pub(super) async fn systemctl(verb: &str, unit: String) -> Result<(), ToolError> {
    tool::run("systemctl", &["--user".into(), verb.into(), unit]).await
}

pub(crate) async fn switch_off(node: u32, off: bool) -> Result<(), ToolError> {
    tool::run(
        "pw-metadata",
        &[
            "-n".into(),
            FILTERS_METADATA.into(),
            node.to_string(),
            SWITCHED_OFF.into(),
            off.to_string(),
            "Spa:String:JSON".into(),
        ],
    )
    .await
}

pub(super) async fn aim(node: u32, device: &str) -> Result<(), ToolError> {
    tool::run(
        "pw-metadata",
        &[
            "-n".into(),
            FILTERS_METADATA.into(),
            node.to_string(),
            AIMED_AT.into(),
            format!("{{ \"node.name\": {} }}", graph::quoted(device)),
            "Spa:String:JSON".into(),
        ],
    )
    .await
}

pub(super) async fn set_live(node: u32, changed: &[(String, f64)]) -> Result<(), ToolError> {
    let params: Vec<String> = changed
        .iter()
        .map(|(port, value)| format!("{} {}", graph::quoted(port), graph::number(*value)))
        .collect();
    let props = format!("{{ params = [ {} ] }}", params.join(" "));
    tool::run(
        "pw-cli",
        &["set-param".into(), node.to_string(), "Props".into(), props],
    )
    .await
}
