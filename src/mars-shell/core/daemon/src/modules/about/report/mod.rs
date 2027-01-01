mod computer;
mod errors;
mod places;
pub mod private_words;
mod saving;
mod text;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use mars_redaction::{Kept, PrivateWords, Redaction};
use serde_json::{Value, json};

use super::software;
use crate::args;
use crate::mailbox::CmdError;
use text::Report;

pub const KEPT_WORDS: Kept = Kept::words(&[
    "mars",
    "root",
    "user",
    "home",
    "host",
    "kernel",
    "linux",
    "localhost",
]);

#[derive(Clone, Default)]
pub(super) struct Known(Arc<Mutex<Option<Arc<PrivateWords>>>>);

impl Known {
    async fn read(&self, root: &Path) -> Arc<PrivateWords> {
        let gathered = private_words::read(root).await;
        let words = Arc::new(gathered.words);
        *self.0.lock().expect("no holder of this lock panics") =
            gathered.every_service_answered.then(|| Arc::clone(&words));
        words
    }

    async fn since_the_report_opened(&self, root: &Path) -> Arc<PrivateWords> {
        let known = self
            .0
            .lock()
            .expect("no holder of this lock panics")
            .clone();
        match known {
            Some(known) => known,
            None => self.read(root).await,
        }
    }
}

pub(super) async fn sections(root: PathBuf, known: Known) -> Result<Value, CmdError> {
    let private = known.read(&root).await;
    let mars = software::mars_json().await;
    let hyprland = software::hyprland_version().await;
    tokio::task::spawn_blocking(move || {
        let redaction = Redaction::new(&private, KEPT_WORDS);
        let computer = computer::lines(&root, &mars, hyprland.as_deref());
        let errors = errors::since_start().map(|errors| errors.lines(&redaction));
        json!({
            "computer": computer.join("\n"),
            "errors": errors.map(|lines| lines.join("\n")),
            "whole_log": errors::sees_whole_log(&root),
        })
    })
    .await
    .map_err(|error| CmdError::new("failed", error.to_string()))
}

pub(super) async fn composed(
    root: PathBuf,
    known: Known,
    request: Value,
) -> Result<Value, CmdError> {
    let said = args::text(&request, "said")?.trim().to_string();
    let computer = args::optional_text(&request, "computer")?.map(str::to_string);
    let errors = args::optional_text(&request, "errors")?.map(str::to_string);
    let private = known.since_the_report_opened(&root).await;
    tokio::task::spawn_blocking(move || {
        let redaction = Redaction::new(&private, KEPT_WORDS);
        let report = Report {
            said: redaction.redact(&said),
            computer,
            errors: errors.map(|errors| redaction.redact(&errors)),
        };
        json!({
            "text": report.text(),
            "body": report.body(),
            "link": report.link(),
        })
    })
    .await
    .map_err(|error| CmdError::new("failed", error.to_string()))
}

pub(super) async fn saved(request: Value) -> Result<Value, CmdError> {
    let text = args::filled_text(&request, "text")?.to_string();
    let path = tokio::task::spawn_blocking(move || saving::saved(&saving::folder(), &text))
        .await
        .map_err(|error| CmdError::new("failed", error.to_string()))?
        .map_err(|error| CmdError::new("failed", error.to_string()))?;
    let part =
        |name: Option<&std::ffi::OsStr>| name.map(|name| name.to_string_lossy().into_owned());
    Ok(json!({
        "path": path.display().to_string(),
        "name": part(path.file_name()),
        "folder": part(path.parent().and_then(Path::file_name)),
    }))
}
