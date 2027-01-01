use std::cmp::Ordering;
use std::collections::HashMap;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;
use std::time::UNIX_EPOCH;

use serde_json::Value;
use serde_json::json;

use super::act::Act;
use super::row::Row;
use super::text;
use super::text::Letters;
use super::text::Text;
use super::text::Typos;
use crate::util::age;
use crate::util::file_uri;
use crate::util::py;
use crate::util::xdg;

const LISTING_WORDS: [&str; 5] = ["code", "vscode", "vsc", "project", "projects"];
const LISTED: usize = 5;
const LIST_SCORE: f64 = 50.0;
const MATCH_WEIGHT: f64 = 0.95;
const RECENT_MAX: f64 = 8.0;
const RECENT_DECAY: Duration = Duration::from_hours(7 * 24);
const GLYPH: &str = "\u{F0A1E}";
const VSCODE: &str = "code";
const VSCODE_CLASSES: [&str; 4] = ["com.microsoft.vscode", "code", "code-oss", "vscodium"];

struct Project {
    uri: String,
    name: String,
    location: String,
    local_path: Option<String>,
    used: f64,
    fields: Vec<(Text, f64)>,
}

struct UriParts {
    scheme: String,
    netloc: String,
    path: String,
}

fn split_uri(uri: &str) -> UriParts {
    let (scheme, rest) = match uri.split_once(':') {
        Some((s, r))
            if !s.is_empty()
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) =>
        {
            (s.to_lowercase(), r)
        }
        _ => (String::new(), uri),
    };
    let (netloc, path) = match rest.strip_prefix("//") {
        Some(r) => {
            let end = r.find(['/', '?', '#']).unwrap_or(r.len());
            (r[..end].to_string(), &r[end..])
        }
        None => (String::new(), rest),
    };
    UriParts {
        scheme,
        netloc,
        path: path.split(['?', '#']).next().unwrap_or("").to_string(),
    }
}

fn remote_host(netloc: &str) -> String {
    let netloc = file_uri::percent_decode_lossy(netloc);
    let (kind, rest) = netloc.split_once('+').unwrap_or((&netloc, ""));
    if let Some(host) = host_of_hex_json(rest) {
        return host;
    }
    if rest.is_empty() {
        kind.to_string()
    } else {
        rest.to_string()
    }
}

fn host_of_hex_json(hex: &str) -> Option<String> {
    if !hex.len().is_multiple_of(2) {
        return None;
    }
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| {
            hex.get(i..i + 2)
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
        })
        .collect::<Option<_>>()?;
    let remote: Value = serde_json::from_slice(&bytes).ok()?;
    let host = remote.get("hostName")?.as_str()?.to_string();
    let user = remote
        .get("user")
        .and_then(Value::as_str)
        .filter(|u| !u.is_empty());
    Some(match user {
        Some(user) => format!("{user}@{host}"),
        None => host,
    })
}

fn base_name(path: &str) -> String {
    let last = path.rsplit('/').next().unwrap_or("");
    let base = if last.is_empty() { path } else { last };
    base.strip_suffix(".code-workspace")
        .unwrap_or(base)
        .to_string()
}

impl Project {
    fn new(uri: &str, home: &str) -> Project {
        let parts = split_uri(uri);
        let path = file_uri::percent_decode_lossy(&parts.path)
            .trim_end_matches('/')
            .to_string();
        let name = base_name(&path);
        if parts.scheme != "file" {
            let host = remote_host(&parts.netloc);
            return Project {
                uri: uri.into(),
                location: format!("{host}:{path}"),
                fields: vec![
                    (Text::new(&name), 1.0),
                    (Text::new(&path), 0.6),
                    (Text::new(&host), 0.6),
                ],
                name,
                local_path: None,
                used: 0.0,
            };
        }
        let parent = match path.rsplit_once('/').map_or("", |(p, _)| p) {
            "" if path.starts_with('/') => "/",
            parent => parent,
        };
        Project {
            uri: uri.into(),
            fields: vec![(Text::new(&name), 1.0), (Text::new(parent), 0.6)],
            name,
            location: xdg::with_tilde(Path::new(&path), Path::new(home)),
            local_path: Some(path),
            used: 0.0,
        }
    }

    fn recency_bonus(&self, now: f64) -> f64 {
        let age = (now - self.used).max(0.0);
        RECENT_MAX * (-age / RECENT_DECAY.as_secs_f64()).exp()
    }
}

pub(super) struct Projects {
    newest_first: Vec<Project>,
    window_by_uri: HashMap<String, String>,
    pub claimed: HashSet<String>,
    icon: Option<String>,
}

fn read_uri(folder: &Path) -> Option<String> {
    let workspace: Value =
        serde_json::from_slice(&fs::read(folder.join("workspace.json")).ok()?).ok()?;
    let uri = workspace
        .get("folder")
        .filter(|v| py::truthy(v))
        .or_else(|| workspace.get("workspace"))?
        .as_str()?;
    (!uri.starts_with("vscode-userdata:")).then(|| uri.to_string())
}

fn modified_seconds(path: &Path) -> Option<f64> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    Some(modified.duration_since(UNIX_EPOCH).ok()?.as_secs_f64())
}

fn vscode_title_folder(title: &str) -> String {
    let title = title.trim_matches(py::space);
    if let Some(rest) = title.strip_suffix(" - Visual Studio Code") {
        return rest.rsplit(" - ").next().unwrap_or("").to_string();
    }
    let (folder, _tab) = title.split_once(" · ").unwrap_or((title, ""));
    folder.split(" [").next().unwrap_or("").to_string()
}

fn last_use_by_uri(storage: &Path) -> Vec<(String, f64)> {
    let mut folders: Vec<PathBuf> = fs::read_dir(storage)
        .map(|listing| listing.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    folders.sort();
    let mut used: Vec<(String, f64)> = Vec::new();
    for folder in folders {
        let Some(uri) = read_uri(&folder) else {
            continue;
        };
        let Some(stamp) =
            modified_seconds(&folder.join("state.vscdb")).or_else(|| modified_seconds(&folder))
        else {
            continue;
        };
        match used.iter_mut().find(|(u, _)| *u == uri) {
            Some((_, newest)) => *newest = newest.max(stamp),
            None => used.push((uri, stamp)),
        }
    }
    used
}

impl Projects {
    #[must_use]
    pub(super) fn load(
        storage: &Path,
        home: &str,
        windows: &[Value],
        icon: Option<String>,
    ) -> Projects {
        let mut newest_first: Vec<Project> = last_use_by_uri(storage)
            .into_iter()
            .map(|(uri, used)| Project {
                used,
                ..Project::new(&uri, home)
            })
            .filter(|p| {
                p.local_path
                    .as_ref()
                    .is_none_or(|path| Path::new(path).is_dir())
            })
            .collect();
        newest_first.sort_by(|a, b| b.used.partial_cmp(&a.used).unwrap_or(Ordering::Equal));
        let mut projects = Projects {
            newest_first,
            window_by_uri: HashMap::new(),
            claimed: HashSet::new(),
            icon,
        };
        projects.match_windows(windows);
        projects
    }

    fn match_windows(&mut self, windows: &[Value]) {
        for window in windows {
            let field = |k: &str| window.get(k).and_then(Value::as_str).unwrap_or("");
            if !VSCODE_CLASSES.contains(&text::lower(field("class")).as_str()) {
                continue;
            }
            let folder = vscode_title_folder(field("title"));
            let address = field("address").to_string();
            let Some(project) = self
                .newest_first
                .iter()
                .find(|p| !self.window_by_uri.contains_key(&p.uri) && folder == p.name)
            else {
                continue;
            };
            self.window_by_uri
                .insert(project.uri.clone(), address.clone());
            self.claimed.insert(format!("window:{address}"));
        }
    }

    #[must_use]
    pub(super) fn rows(&self, words: &[String], now: f64) -> Vec<Row> {
        if words.is_empty() {
            return vec![];
        }
        let terms: Vec<String> = words
            .iter()
            .filter(|w| !LISTING_WORDS.contains(&w.as_str()))
            .cloned()
            .collect();
        if terms.is_empty() {
            return self
                .newest_first
                .iter()
                .take(LISTED)
                .map(|p| self.row(p, LIST_SCORE + p.recency_bonus(now), now))
                .collect();
        }
        self.newest_first
            .iter()
            .filter_map(|p| {
                let score = text::best(&terms, &p.fields, Letters::MayScatter, Typos::Refused)?;
                Some(self.row(p, score * MATCH_WEIGHT + p.recency_bonus(now), now))
            })
            .collect()
    }

    fn row(&self, project: &Project, score: f64, now: f64) -> Row {
        let window = self.window_by_uri.get(&project.uri);
        let has_window = window.is_some();
        let mut row = Row::new(
            project.name.clone(),
            if has_window { "Open" } else { "VS Code" },
            score,
            format!("project:{}", project.uri),
        );
        row.sub = if has_window {
            project.location.clone()
        } else {
            format!(
                "{} · used {}",
                project.location,
                age::ago(now - project.used)
            )
        };
        row.running = has_window;
        row.act = Some(match window {
            Some(address) => Act::focus_window(address),
            None => opening(project),
        });
        row.icon.clone_from(&self.icon);
        row.glyph = GLYPH.into();
        if let Some(path) = &project.local_path {
            row.alt = true;
            row.alt_hint = "terminal".into();
            row.alt_act = Some(Act::command(
                "spawn.cmd",
                json!({"argv": [], "terminal": true, "folder": path}),
            ));
        }
        row
    }
}

fn opening(project: &Project) -> Act {
    let argv = match &project.local_path {
        Some(path) => json!([VSCODE, path]),
        None => json!([VSCODE, "--folder-uri", project.uri]),
    };
    Act::command("spawn.cmd", json!({"argv": argv, "app": true}))
}
