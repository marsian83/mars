use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use log::{info, warn};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::api::{self, Api};
use super::snappy;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Team {
    pub id: String,
    pub name: String,
    pub url: String,
    pub domain: String,
    pub icon: String,
    pub token: String,
    pub user_id: String,
}

fn host_or_domain(url: &str, domain: &str) -> String {
    api::host_of(url).map_or_else(|| format!("{domain}.slack.com"), str::to_string)
}

impl Team {
    pub(super) fn host(&self) -> String {
        host_or_domain(&self.url, &self.domain)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Session {
    pub team: String,
    pub domain: String,
    pub name: String,
    pub url: String,
    pub user_id: String,
    pub token: String,
    pub d: String,
    pub icon: String,
}

const FILE: &str = "session.json";

impl Session {
    pub(super) fn of(team: &Team, d: &str) -> Self {
        Self {
            team: team.id.clone(),
            domain: team.domain.clone(),
            name: team.name.clone(),
            url: team.url.clone(),
            user_id: team.user_id.clone(),
            token: team.token.clone(),
            d: d.to_string(),
            icon: team.icon.clone(),
        }
    }

    pub(super) fn host(&self) -> String {
        host_or_domain(&self.url, &self.domain)
    }

    pub(super) fn load(dir: &Path) -> Option<Self> {
        let text = fs::read_to_string(dir.join(FILE)).ok()?;
        serde_json::from_str(&text)
            .ok()
            .filter(|s: &Session| !s.token.is_empty() && !s.d.is_empty())
    }
    pub(super) fn save(&self, dir: &Path) -> Result<()> {
        use std::io::Write as _;
        use std::os::unix::fs::OpenOptionsExt as _;
        let part = dir.join(format!("{FILE}.part"));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&part)?;
        file.write_all(serde_json::to_string_pretty(self)?.as_bytes())?;
        file.sync_all()?;
        fs::rename(part, dir.join(FILE))?;
        Ok(())
    }

    pub(super) fn forget(dir: &Path) -> Result<()> {
        match fs::remove_file(dir.join(FILE)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}

pub(super) fn zen_profile(root: &Path) -> Option<PathBuf> {
    let ini = fs::read_to_string(root.join("profiles.ini")).ok()?;
    let path = default_profile(&ini)?;
    let path = Path::new(&path);
    Some(if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    })
}

fn default_profile(ini: &str) -> Option<String> {
    let mut section = String::new();
    let mut installed = None;
    let (mut path, mut is_default) = (None::<String>, false);
    let mut marked = None;
    let mut profiles = Vec::new();
    for line in ini.lines().map(str::trim).chain(std::iter::once("[end]")) {
        if line.starts_with('[') {
            if section.starts_with("Profile")
                && let Some(path) = path.take()
            {
                if is_default {
                    marked = Some(path.clone());
                }
                profiles.push(path);
            }
            is_default = false;
            section = line.trim_matches(['[', ']']).to_string();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if section.starts_with("Install") && key == "Default" {
            installed = installed.or_else(|| Some(value.to_string()));
        } else if section.starts_with("Profile") {
            match key {
                "Path" => path = Some(value.to_string()),
                "Default" => is_default = value == "1",
                _ => {}
            }
        }
    }
    installed
        .or(marked)
        .or_else(|| (profiles.len() == 1).then(|| profiles.remove(0)))
}

fn copied(database: &Path, dir: &Path, name: &str) -> Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let copy = dir.join(name);
    for suffix in ["-wal", "-shm"] {
        fs::remove_file(dir.join(format!("{name}{suffix}"))).ok();
    }
    fs::copy(database, &copy).with_context(|| format!("copying {}", database.display()))?;
    let wal = PathBuf::from(format!("{}-wal", database.display()));
    if wal.exists() {
        fs::copy(&wal, dir.join(format!("{name}-wal")))?;
    }
    Ok(copy)
}

fn open(copy: &Path) -> Result<Connection> {
    Ok(Connection::open_with_flags(
        copy,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?)
}

fn cookie(copy: &Path) -> Result<Option<String>> {
    let db = open(copy)?;
    Ok(db
        .query_row(
            "SELECT value FROM moz_cookies WHERE host = '.slack.com' AND name = 'd' AND originAttributes = ''
             ORDER BY lastAccessed DESC LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()?)
}

fn local_config(copy: &Path) -> Result<Option<Value>> {
    let db = open(copy)?;
    let row: Option<(i64, i64, Vec<u8>)> = db
        .query_row("SELECT compression_type, conversion_type, value FROM data WHERE key = 'localConfig_v2'", [], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .optional()?;
    let Some((compression, conversion, value)) = row else {
        return Ok(None);
    };
    let bytes = if compression == 1 {
        snappy::decompress(&value)?
    } else {
        value
    };
    let text = if conversion == 1 {
        String::from_utf8(bytes)?
    } else {
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        String::from_utf16(&units)?
    };
    Ok(Some(serde_json::from_str(&text)?))
}

pub(super) fn teams_of(config: &Value) -> Vec<Team> {
    let Some(teams) = config.get("teams").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut found: Vec<Team> = teams
        .iter()
        .filter(|(id, _)| !id.starts_with('E'))
        .filter_map(|(id, team)| {
            let text = |key: &str| {
                team.get(key)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            let url = text("url");
            let domain = match text("domain") {
                domain if !domain.is_empty() => domain,
                _ => api::host_of(&url)?.split('.').next()?.to_string(),
            };
            let url = if url.is_empty() {
                format!("https://{domain}.slack.com/")
            } else {
                url
            };
            Some(Team {
                id: team
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or(id)
                    .to_string(),
                name: text("name"),
                url,
                domain,
                icon: icon_of(team.get("icon")),
                token: text("token"),
                user_id: text("user_id"),
            })
        })
        .collect();
    found.sort_by_key(|team| team.name.to_lowercase());
    found
}

fn icon_of(icon: Option<&Value>) -> String {
    match icon {
        Some(Value::String(url)) => url.clone(),
        Some(Value::Object(sizes)) => [
            "image_132",
            "image_102",
            "image_88",
            "image_68",
            "image_44",
            "image_34",
        ]
        .iter()
        .find_map(|key| sizes.get(*key).and_then(Value::as_str))
        .unwrap_or_default()
        .to_string(),
        _ => String::new(),
    }
}

struct Copies<'a>(&'a Path);

impl Drop for Copies<'_> {
    fn drop(&mut self) {
        for name in ["cookies.sqlite", "data.sqlite"] {
            for suffix in ["", "-wal", "-shm"] {
                fs::remove_file(self.0.join(format!("{name}{suffix}"))).ok();
            }
        }
    }
}

pub(super) fn read_zen(profile: &Path, scratch: &Path) -> Result<(String, Vec<Team>)> {
    let _copies = Copies(scratch);
    let cookies = copied(&profile.join("cookies.sqlite"), scratch, "cookies.sqlite")?;
    let d = cookie(&cookies)?.filter(|d| !d.is_empty());
    let storage = profile.join("storage/default/https+++app.slack.com/ls/data.sqlite");
    let config = if storage.exists() {
        local_config(&copied(&storage, scratch, "data.sqlite")?)?
    } else {
        None
    };
    let Some(d) = d else {
        bail!("Zen has no Slack session (no d cookie)")
    };
    Ok((d, config.as_ref().map(teams_of).unwrap_or_default()))
}

pub(super) fn token_in_page(html: &str) -> Option<String> {
    let at = html.find("\"api_token\":\"xoxc-")? + "\"api_token\":\"".len();
    let token: String = html[at..].chars().take_while(|c| *c != '"').collect();
    (token.len() > 10 && token.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .then_some(token)
}

pub(super) async fn checked(team: &Team, d: &str, ua: &str) -> Option<Team> {
    let mut team = team.clone();
    let host = team.host();
    if !team.token.is_empty() {
        match Api::new(&host, &team.id, &team.token, d, ua)
            .call("auth.test", &[])
            .await
        {
            Ok(said) => return Some(with_auth(team, &said)),
            Err(e) => info!("{} ({host}): {e:#}", team.name),
        }
    }
    let api = Api::new(&host, &team.id, "", d, ua);
    let page = match api.page(&format!("https://{host}/ssb/redirect")).await {
        Ok(page) => page,
        Err(e) => {
            warn!("{host}'s page: {e:#}");
            return None;
        }
    };
    team.token = token_in_page(&page)?;
    match Api::new(&host, &team.id, &team.token, d, ua)
        .call("auth.test", &[])
        .await
    {
        Ok(said) => Some(with_auth(team, &said)),
        Err(e) => {
            info!("{} ({host}) isn't signed in: {e:#}", team.name);
            None
        }
    }
}

fn with_auth(mut team: Team, said: &Value) -> Team {
    let text = |key: &str| {
        said.get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    if team.user_id.is_empty() {
        team.user_id = text("user_id");
    }
    if team.name.is_empty() {
        team.name = text("team");
    }
    if let Some(url) = said
        .get("url")
        .and_then(Value::as_str)
        .filter(|url| url.starts_with("https://"))
    {
        team.url = url.to_string();
    }
    team
}

#[cfg(test)]
mod tests;
