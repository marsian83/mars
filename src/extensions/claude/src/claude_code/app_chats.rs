use std::fs;
use std::fs::File;
use std::io;
use std::io::BufRead;
use std::io::BufReader;
use std::path::Path;
use std::path::PathBuf;
use std::time::UNIX_EPOCH;

use jiff::Timestamp;
use mars_ext::util::age;
use mars_ext::util::py;
use serde::Deserialize;
use serde_json::Value;
use serde_json::json;

use crate::files;
use crate::session::STARTED_FROM_AFAR;
use crate::text::first_line;

const MOST_LISTED: usize = 10;
const TITLE_CHARS: usize = 60;
const TYPED_BY_A_PERSON: &str = "human";

#[derive(Debug)]
pub(super) struct AppChat {
    id: String,
    title: String,
    last_message: f64,
}

struct Transcript {
    path: PathBuf,
    written: f64,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Marks {
    entrypoint: Option<String>,
    cwd: Option<PathBuf>,
    origin: Option<Origin>,
}

#[derive(Deserialize)]
struct Origin {
    kind: String,
}

#[derive(Deserialize)]
struct Dated {
    #[serde(rename = "type")]
    kind: String,
    timestamp: String,
}

#[must_use]
pub(super) fn latest_in(folder: &Path, projects: &Path) -> Vec<AppChat> {
    let mut transcripts: Vec<Transcript> = subfolders(projects)
        .into_iter()
        .filter(|project| is_project_of(project, folder))
        .flat_map(|project| transcripts_in(&project))
        .collect();
    transcripts.sort_by(|a, b| b.written.total_cmp(&a.written));
    let mut latest: Vec<AppChat> = Vec::new();
    for transcript in transcripts {
        let oldest_listed = latest.get(MOST_LISTED - 1);
        if oldest_listed.is_some_and(|chat| chat.last_message >= transcript.written) {
            break;
        }
        if let Some(chat) = chat_of(&transcript) {
            let place = latest.partition_point(|other| other.last_message >= chat.last_message);
            latest.insert(place, chat);
            latest.truncate(MOST_LISTED);
        }
    }
    latest
}

#[must_use]
pub(super) fn rows(chats: &[AppChat], now: f64) -> Value {
    let row = |chat: &AppChat| {
        json!({"id": chat.id, "title": chat.title,
            "sub": py::upper_first(&age::ago(now - chat.last_message))})
    };
    chats.iter().map(row).collect()
}

fn subfolders(projects: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(projects) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect()
}

fn transcripts_in(project: &Path) -> Vec<Transcript> {
    let Ok(entries) = fs::read_dir(project) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            path.extension().filter(|kind| *kind == "jsonl")?;
            let written = entry.metadata().ok()?.modified().ok()?;
            let written = written.duration_since(UNIX_EPOCH).ok()?.as_secs_f64();
            Some(Transcript { path, written })
        })
        .collect()
}

fn is_project_of(project: &Path, folder: &Path) -> bool {
    let named_after = |cwd: &PathBuf| {
        let name = files::project_name(&cwd.to_string_lossy());
        project.file_name().is_some_and(|own| *own == *name)
    };
    let cwd = transcripts_in(project)
        .iter()
        .filter_map(|transcript| first_cwd(&transcript.path))
        .find(named_after);
    cwd.is_some_and(|cwd| {
        cwd == folder
            || matches!((cwd.canonicalize(), folder.canonicalize()), (Ok(a), Ok(b)) if a == b)
    })
}

fn first_cwd(transcript: &Path) -> Option<PathBuf> {
    lines(transcript).ok()?.find_map(|line| marks_of(&line).cwd)
}

fn chat_of(transcript: &Transcript) -> Option<AppChat> {
    let asked = first_message_from_the_app(&transcript.path)?;
    let end = files::read_last_bytes(&transcript.path).ok()?;
    let named = files::tail_of(&end);
    let title = [&named.title, &asked, &named.prompt]
        .map(|words| first_line(words.trim_start(), TITLE_CHARS))
        .into_iter()
        .find(|title| !title.is_empty())
        .unwrap_or_else(|| "Untitled chat".into());
    Some(AppChat {
        id: transcript.path.file_stem()?.to_str()?.to_string(),
        title,
        last_message: last_message_at(&end).unwrap_or(transcript.written),
    })
}

fn first_message_from_the_app(transcript: &Path) -> Option<String> {
    let mut asked = None;
    let mut from_afar = false;
    for line in lines(transcript).ok()? {
        let marks = marks_of(&line);
        if let Some(entrypoint) = marks.entrypoint {
            from_afar = entrypoint == STARTED_FROM_AFAR;
            if !from_afar {
                return None;
            }
        }
        if asked.is_none()
            && marks
                .origin
                .is_some_and(|origin| origin.kind == TYPED_BY_A_PERSON)
        {
            asked = Some(words_of(&line));
        }
        if from_afar && asked.is_some() {
            return asked;
        }
    }
    None
}

fn words_of(line: &[u8]) -> String {
    let entry: Value = serde_json::from_slice(line).unwrap_or_default();
    match &entry["message"]["content"] {
        Value::String(words) => words.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| part["text"].as_str())
            .find(|words| !words.trim().is_empty())
            .unwrap_or_default()
            .to_string(),
        _ => String::new(),
    }
}

fn last_message_at(end: &[u8]) -> Option<f64> {
    end.rsplit(|&byte| byte == b'\n')
        .filter_map(|line| serde_json::from_slice::<Dated>(line).ok())
        .filter(|entry| matches!(entry.kind.as_str(), "user" | "assistant"))
        .find_map(|entry| entry.timestamp.parse::<Timestamp>().ok())
        .map(|at| at.as_duration().as_secs_f64())
}

fn marks_of(line: &[u8]) -> Marks {
    serde_json::from_slice(line).unwrap_or_default()
}

fn lines(path: &Path) -> io::Result<impl Iterator<Item = Vec<u8>> + use<>> {
    let split = BufReader::new(File::open(path)?).split(b'\n');
    Ok(split.map_while(Result::ok))
}
