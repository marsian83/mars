use std::collections::HashMap;
use std::fs;
use std::fs::File;
use std::io;
use std::io::Read;
use std::io::Seek;
use std::io::SeekFrom;
use std::path::Path;
use std::path::PathBuf;
use std::time::SystemTime;

use mars_ext::util::py;
use serde_json::Value;

use super::remotes::RemoteTail;
use super::session::Session;
use super::session::shown_in_list;
use super::text::first_line;
use super::text::last_step;

pub(super) const TRANSCRIPT_TAIL_BYTES: usize = 256 * 1024;
const START_TIME_FIELD_AFTER_NAME: usize = 19;
const TITLE_FROM_PROMPT_CHARS: usize = 60;

const TITLE_MARKS: [&[u8]; 3] = [
    br#""type":"custom-title""#,
    br#""type":"ai-title""#,
    br#""type":"last-prompt""#,
];

#[must_use]
pub(super) fn read_sessions(
    dir: &Path,
    mut before: HashMap<i32, Session>,
) -> HashMap<i32, Session> {
    let mut found = HashMap::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return found;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(stem) = name.strip_suffix(".json") else {
            continue;
        };
        let parsed = fs::read(entry.path())
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .and_then(|file| Some((Session::parse(&file)?, file)));
        let Some((session, file)) = parsed else {
            let kept = stem.parse::<i32>().ok().and_then(|pid| before.remove(&pid));
            if let Some(kept) = kept {
                found.insert(kept.pid, kept);
            }
            continue;
        };
        if shown_in_list(&file) && still_running(&session) {
            found.insert(session.pid, session);
        }
    }
    found
}

#[must_use]
fn still_running(session: &Session) -> bool {
    let Ok(stat) = fs::read_to_string(format!("/proc/{}/stat", session.pid)) else {
        return false;
    };
    if session.proc_start.is_empty() {
        return true;
    }
    let after_name = stat.rsplit_once(')').map_or("", |(_, rest)| rest);
    after_name
        .split_whitespace()
        .nth(START_TIME_FIELD_AFTER_NAME)
        == Some(session.proc_start.as_str())
}

#[must_use]
pub(super) fn project_name(cwd: &str) -> String {
    cwd.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

#[must_use]
pub(super) fn transcript(projects: &Path, session: &Session) -> Option<PathBuf> {
    if session.id.is_empty() {
        return None;
    }
    let file = format!("{}.jsonl", session.id);
    let path = projects.join(project_name(&session.cwd)).join(&file);
    if path.exists() {
        return Some(path);
    }
    fs::read_dir(projects)
        .ok()?
        .flatten()
        .map(|entry| entry.path().join(&file))
        .find(|path| path.exists())
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Tail {
    pub title: String,
    pub named: bool,
    pub prompt: String,
    pub doing: String,
}

pub(super) fn read_last_bytes(path: &Path) -> io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    let size = file.seek(SeekFrom::End(0))?;
    file.seek(SeekFrom::Start(
        size.saturating_sub(TRANSCRIPT_TAIL_BYTES as u64),
    ))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

#[must_use]
fn read_tail(path: &Path) -> Tail {
    read_last_bytes(path)
        .map(|bytes| tail_of(&bytes))
        .unwrap_or_default()
}

fn step_said_by(line: &[u8]) -> Option<String> {
    if contains(line, br#""isSidechain":true"#) {
        return None;
    }
    if contains(line, br#""type":"assistant""#) && contains(line, br#""tool_use""#) {
        return last_step(line);
    }
    if contains(line, br#""type":"user""#) && !contains(line, br#""tool_result""#) {
        return Some(String::new());
    }
    None
}

#[must_use]
pub(super) fn tail_of(data: &[u8]) -> Tail {
    let mut lines: Vec<&[u8]> = data.split(|&b| b == b'\n').collect();
    let maybe_cut_mid_line = data.len() == TRANSCRIPT_TAIL_BYTES;
    if maybe_cut_mid_line {
        lines.remove(0);
    }
    tail_of_split(&lines)
}

#[must_use]
fn tail_of_lines(data: &[u8]) -> Tail {
    let lines: Vec<&[u8]> = data.split(|&b| b == b'\n').collect();
    tail_of_split(&lines)
}

fn tail_of_split(lines: &[&[u8]]) -> Tail {
    let (mut custom_title, mut ai_title, mut prompt) = (None, None, None);
    let mut step: Option<String> = None;
    for line in lines.iter().rev() {
        if step.is_none() {
            step = step_said_by(line);
        }
        if !TITLE_MARKS.iter().any(|mark| contains(line, mark)) {
            continue;
        }
        let Ok(entry) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        let field = |key: &str| entry.get(key).filter(|v| py::truthy(v)).map(py::stringify);
        match entry.get("type").and_then(Value::as_str) {
            Some("custom-title") if custom_title.is_none() => custom_title = field("customTitle"),
            Some("ai-title") if ai_title.is_none() => ai_title = field("aiTitle"),
            Some("last-prompt") if prompt.is_none() => prompt = field("lastPrompt"),
            _ => {}
        }
        if custom_title.is_some() && ai_title.is_some() && prompt.is_some() && step.is_some() {
            break;
        }
    }
    Tail {
        title: custom_title.or(ai_title).unwrap_or_default(),
        prompt: prompt.unwrap_or_default(),
        doing: step.unwrap_or_default(),
        ..Tail::default()
    }
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stamp {
    File {
        length: u64,
        modified: Option<SystemTime>,
    },
    Remote(u64),
}

fn stamp_of(path: &Path) -> Option<Stamp> {
    let meta = fs::metadata(path).ok()?;
    Some(Stamp::File {
        length: meta.len(),
        modified: meta.modified().ok(),
    })
}

#[derive(Default)]
pub(super) struct Titles {
    cache: HashMap<String, (Option<Stamp>, Tail)>,
}

impl Titles {
    pub(super) fn describe(
        &mut self,
        projects: &Path,
        session: &Session,
        remote: Option<&RemoteTail>,
    ) -> Tail {
        let path = transcript(projects, session).filter(|_| session.host.is_empty());
        let stamp = if session.host.is_empty() {
            path.as_deref().and_then(stamp_of)
        } else {
            remote.map(|tail| Stamp::Remote(tail.version))
        };
        let changed = self
            .cache
            .get(&session.id)
            .is_none_or(|(had, _)| *had != stamp);
        if changed {
            let tail = match (&path, remote) {
                (Some(path), _) if stamp.is_some() => read_tail(path),
                (None, Some(remote)) => tail_of_lines(&remote.lines),
                _ => Tail::default(),
            };
            self.cache.insert(session.id.clone(), (stamp, tail));
        }
        let tail = &self.cache[&session.id].1;
        Tail {
            title: title(session, tail),
            named: (session.named_by_user && !session.name.is_empty()) || !tail.title.is_empty(),
            prompt: tail.prompt.clone(),
            doing: tail.doing.clone(),
        }
    }

    pub(super) fn keep(&mut self, live: &[Session]) {
        self.cache
            .retain(|id, _| live.iter().any(|session| &session.id == id));
    }
}

fn title(session: &Session, tail: &Tail) -> String {
    if session.named_by_user && !session.name.is_empty() {
        return session.name.clone();
    }
    if !tail.title.is_empty() {
        return tail.title.clone();
    }
    let from_prompt = first_line(&tail.prompt, TITLE_FROM_PROMPT_CHARS);
    if !from_prompt.is_empty() {
        return from_prompt;
    }
    if session.fresh() {
        "New session".into()
    } else {
        session.project()
    }
}

#[must_use]
pub(super) fn read_seen(path: &Path) -> HashMap<String, f64> {
    let Ok(text) = fs::read(path) else {
        return HashMap::new();
    };
    let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(&text) else {
        return HashMap::new();
    };
    map.into_iter()
        .filter_map(|(id, seen)| Some((id, seen.as_f64()?)))
        .collect()
}

pub(super) fn write_seen(path: &Path, seen: &HashMap<String, f64>) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let partial = path.with_extension("tmp");
    fs::write(&partial, serde_json::to_vec(seen)?)?;
    fs::rename(partial, path)
}
