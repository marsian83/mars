use std::borrow::Cow;
use std::fs;
use std::io::{self, Write as _};
use std::os::unix::fs::FileExt as _;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use super::super::answered::AnsweredScan;
use super::super::job::{ClashAnswer, JobId, JobKind, Settled, SettledClash, SourcePrint};
use crate::util::wire_path::StoredPath;

pub(super) const EXTENSION: &str = "jsonl";
pub(super) const OLDER_EXTENSION: &str = "json";

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Record {
    pub(super) kind: String,
    pub(super) sources: Vec<StoredPath>,
    pub(super) into: Option<StoredPath>,
    pub(super) window: Option<String>,
    pub(super) started: f64,
    pub(super) on_clash: Option<ClashAnswer>,
    pub(super) answered: Vec<AnsweredScan>,
    pub(super) settled_clashes: Vec<SettledClash>,
    pub(super) partly_landed: Vec<Settled>,
    pub(super) prints: Vec<SourcePrint>,
    #[serde(skip_serializing)]
    pub(super) finished: Vec<StoredPath>,
    #[serde(skip_serializing)]
    pub(super) temp_folders: Vec<StoredPath>,
    #[serde(skip_serializing)]
    pub(super) replacing: Option<StoredPath>,
    #[serde(skip)]
    pub(super) unreadable: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Line<'told> {
    Answered(Cow<'told, AnsweredScan>),
    SettledClash(Cow<'told, SettledClash>),
    Finished(StoredPath),
    TempFolder(StoredPath),
    Replacing(StoredPath),
    Replaced,
}
pub(super) fn path_of(folder: &Path, id: JobId, kind: JobKind) -> PathBuf {
    folder.join(format!("{id}.{kind}.{EXTENSION}"))
}

pub(super) fn appended_to(path: &Path) -> io::Result<(fs::File, u64)> {
    let mut file = fs::OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .open(path)?;
    let length = file.metadata()?.len();
    if length > 0 && !ends_a_line(&file, length)? {
        file.write_all(b"\n")?;
    }
    Ok((file, length))
}

fn ends_a_line(file: &fs::File, length: u64) -> io::Result<bool> {
    let mut last = [0];
    file.read_exact_at(&mut last, length - 1)?;
    Ok(last == *b"\n")
}

pub(super) fn line_of(value: &impl Serialize) -> io::Result<Vec<u8>> {
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    Ok(line)
}

pub(super) fn job_of(file: &Path) -> Option<(JobId, &str)> {
    let extension = file.extension()?;
    if extension != EXTENSION && extension != OLDER_EXTENSION {
        return None;
    }
    let stem = file.file_stem()?.to_str()?;
    let (id, kind) = stem.split_once('.').unwrap_or((stem, ""));
    Some((id.parse().ok()?, kind))
}

pub(super) fn recorded(file: &Path, kind_in_name: &str) -> Record {
    let text = fs::read(file).unwrap_or_default();
    let mut lines = text.split(|byte| *byte == b'\n');
    let mut record = lines
        .next()
        .and_then(|first| serde_json::from_slice(first).ok())
        .unwrap_or_else(|| Record {
            kind: kind_in_name.to_string(),
            started: modified_s(file),
            unreadable: true,
            ..Record::default()
        });
    for line in lines.filter_map(|line| serde_json::from_slice(line).ok()) {
        match line {
            Line::Answered(scan) => record.answered.push(scan.into_owned()),
            Line::SettledClash(clash) => record.settled_clashes.push(clash.into_owned()),
            Line::Finished(source) => record.finished.push(source),
            Line::TempFolder(folder) => record.temp_folders.push(folder),
            Line::Replacing(target) => record.replacing = Some(target),
            Line::Replaced => record.replacing = None,
        }
    }
    record
}

pub(super) fn modified_s(file: &Path) -> f64 {
    fs::metadata(file)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .map_or(0.0, |since| since.as_secs_f64())
}
