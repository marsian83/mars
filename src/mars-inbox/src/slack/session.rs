//! Signing in with the Slack session the browser already has: Zen's `d` cookie and the
//! web client's token for each workspace, read from copies of Zen's profile databases (with
//! their WAL, which holds what the browser hasn't written back yet). No browser runs.
//!
//! The chosen workspace is kept in `session.json` (readable by you alone); Zen is read again
//! only when Slack ends that session.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use log::{info, warn};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::api::{self, Api};
use super::snappy;

/// One workspace the browser is signed in to, as its local config tells.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Team {
    pub id: String,
    pub name: String,
    /// "https://vectorshift.slack.com/"
    pub url: String,
    /// "vectorshift"
    pub domain: String,
    /// The workspace's icon, as an address.
    pub icon: String,
    pub token: String,
    pub user_id: String,
}

impl Team {
    /// "vectorshift.slack.com": where its API is, and what the account is called.
    pub fn host(&self) -> String {
        api::host_of(&self.url)
            .map(str::to_string)
            .unwrap_or_else(|| format!("{}.slack.com", self.domain))
    }
}

/// The workspace chosen, kept between runs.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub team: String,
    pub domain: String,
    pub name: String,
    pub url: String,
    pub user_id: String,
    pub token: String,
    /// The `d` cookie as Zen stores it.
    pub d: String,
    pub icon: String,
}

const FILE: &str = "session.json";

impl Session {
    pub fn of(team: &Team, d: &str) -> Self {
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

    pub fn host(&self) -> String {
        api::host_of(&self.url)
            .map(str::to_string)
            .unwrap_or_else(|| format!("{}.slack.com", self.domain))
    }

    pub fn load(dir: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(dir.join(FILE)).ok()?;
        serde_json::from_str(&text)
            .ok()
            .filter(|s: &Session| !s.token.is_empty() && !s.d.is_empty())
    }

    /// Kept readable by you alone, written whole or not at all.
    pub fn save(&self, dir: &Path) -> Result<()> {
        use std::io::Write as _;
        use std::os::unix::fs::OpenOptionsExt as _;
        let part = dir.join(format!("{FILE}.part"));
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&part)?;
        file.write_all(serde_json::to_string_pretty(self)?.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(part, dir.join(FILE))?;
        Ok(())
    }

    pub fn forget(dir: &Path) -> Result<()> {
        match std::fs::remove_file(dir.join(FILE)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}

/// Zen's default profile under `root` (`~/.zen`): the one its `[Install…]` section names,
/// else the profile marked `Default=1`.
pub fn zen_profile(root: &Path) -> Option<PathBuf> {
    let ini = std::fs::read_to_string(root.join("profiles.ini")).ok()?;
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

/// A live database copied (with its WAL) into `dir` to be read there: the browser keeps
/// writing the original, and what's in its WAL isn't in the main file yet.
fn copied(database: &Path, dir: &Path, name: &str) -> Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let copy = dir.join(name);
    for suffix in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(dir.join(format!("{name}{suffix}")));
    }
    std::fs::copy(database, &copy).with_context(|| format!("copying {}", database.display()))?;
    let wal = PathBuf::from(format!("{}-wal", database.display()));
    if wal.exists() {
        std::fs::copy(&wal, dir.join(format!("{name}-wal")))?;
    }
    Ok(copy)
}

fn open(copy: &Path) -> Result<Connection> {
    // (read-write on our own copy, so SQLite takes in what its WAL holds)
    Ok(Connection::open_with_flags(
        copy,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?)
}

/// The `d` cookie (as stored: percent-encoded), outside container tabs.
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

/// The web client's `localConfig_v2` (JSON), as Firefox keeps it in its local storage:
/// raw Snappy when `compression_type` is 1, UTF-8 when `conversion_type` is 1 (else UTF-16).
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

/// The workspaces in the web client's config, an enterprise's own entry (`E…`) left out.
pub fn teams_of(config: &Value) -> Vec<Team> {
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

/// A workspace's icon address: the string itself, or the largest of Slack's sizes.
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

/// The copies of Zen's databases (they hold the cookie and the tokens), removed however
/// reading them ends.
struct Copies<'a>(&'a Path);

impl Drop for Copies<'_> {
    fn drop(&mut self) {
        for name in ["cookies.sqlite", "data.sqlite"] {
            for suffix in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(self.0.join(format!("{name}{suffix}")));
            }
        }
    }
}

/// What Zen's profile holds: the `d` cookie, and the workspaces with their tokens.
pub fn read_zen(profile: &Path, scratch: &Path) -> Result<(String, Vec<Team>)> {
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

/// The web client's token in a workspace's page (`ssb/redirect`): `"api_token":"xoxc-…"`.
pub fn token_in_page(html: &str) -> Option<String> {
    let at = html.find("\"api_token\":\"xoxc-")? + "\"api_token\":\"".len();
    let token: String = html[at..].chars().take_while(|c| *c != '"').collect();
    (token.len() > 10 && token.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .then_some(token)
}

/// The workspace signed in with this cookie, its token checked (`auth.test`); a token that
/// no longer works is fetched again from the workspace's page once. None when it isn't
/// signed in at all.
pub async fn checked(team: &Team, d: &str, ua: &str) -> Option<Team> {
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
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("mars-inbox-slack-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A made-up profile: a cookies.sqlite with Slack's `d` (and a container tab's, and
    /// another site's), and the app's local storage holding `localConfig_v2` compressed.
    fn made_up_profile(root: &Path, compressed: bool) -> PathBuf {
        let profile = root.join("Profiles/abc.Default (release)");
        std::fs::create_dir_all(profile.join("storage/default/https+++app.slack.com/ls")).unwrap();
        std::fs::write(
            root.join("profiles.ini"),
            "[Profile1]\nName=Other\nIsRelative=1\nPath=Profiles/zzz.other\n\n\
             [Profile0]\nName=Default (release)\nIsRelative=1\nPath=Profiles/abc.Default (release)\nDefault=1\n\n\
             [Install6ED35B3CA1B3DD9C]\nDefault=Profiles/abc.Default (release)\nLocked=1\n\n[General]\nVersion=2\n",
        )
        .unwrap();
        let cookies = Connection::open(profile.join("cookies.sqlite")).unwrap();
        cookies.pragma_update(None, "journal_mode", "WAL").unwrap();
        cookies
            .execute_batch(
                "CREATE TABLE moz_cookies (id INTEGER PRIMARY KEY, originAttributes TEXT NOT NULL DEFAULT '', name TEXT,
                    value TEXT, host TEXT, path TEXT, lastAccessed INTEGER);
                 INSERT INTO moz_cookies (originAttributes, name, value, host, path, lastAccessed) VALUES
                    ('', 'd', 'xoxd-abc%2Bdef%2F%3D', '.slack.com', '/', 20),
                    ('^userContextId=2', 'd', 'xoxd-container', '.slack.com', '/', 30),
                    ('', 'd', 'other-site', '.example.com', '/', 40),
                    ('', 'd-s', '1700000000', '.slack.com', '/', 50);",
            )
            .unwrap();
        // (kept open: what it wrote is still in its WAL when the profile is read)
        std::mem::forget(cookies);
        let config = serde_json::json!({
            "teams": {
                "T0AAA": {"id": "T0AAA", "name": "Made Up", "url": "https://madeup.slack.com/", "domain": "madeup",
                          "token": "xoxc-1-2-3-abc", "user_id": "U0ME", "icon": {"image_44": "https://a/44.png", "image_88": "https://a/88.png"}},
                "E0ORG": {"id": "E0ORG", "name": "An Org", "url": "https://org.enterprise.slack.com/", "token": "xoxc-org"},
                "T0BBB": {"id": "T0BBB", "name": "Another", "url": "https://another.slack.com/", "token": "", "icon": "https://b/i.png"}
            }
        });
        let text = config.to_string();
        let (compression, value) = if compressed {
            (1, literal_snappy(text.as_bytes()))
        } else {
            (0, text.into_bytes())
        };
        let storage =
            Connection::open(profile.join("storage/default/https+++app.slack.com/ls/data.sqlite"))
                .unwrap();
        storage
            .execute_batch(
                "CREATE TABLE data (key TEXT PRIMARY KEY, utf16_length INTEGER, conversion_type INTEGER,
                    compression_type INTEGER, last_access_time INTEGER, value BLOB);",
            )
            .unwrap();
        storage
            .execute(
                "INSERT INTO data (key, utf16_length, conversion_type, compression_type, last_access_time, value)
                 VALUES ('localConfig_v2', 0, 1, ?1, 0, ?2)",
                rusqlite::params![compression, value],
            )
            .unwrap();
        profile
    }

    /// Snappy of only literals (a valid stream, as a compressor might write for short text).
    fn literal_snappy(bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut n = bytes.len();
        loop {
            let low = (n & 0x7f) as u8;
            n >>= 7;
            if n == 0 {
                out.push(low);
                break;
            }
            out.push(low | 0x80);
        }
        for chunk in bytes.chunks(60) {
            out.push(((chunk.len() - 1) as u8) << 2);
            out.extend_from_slice(chunk);
        }
        out
    }

    #[test]
    fn the_session_zen_holds_is_read_from_copies() {
        for compressed in [true, false] {
            let root = scratch(&format!("zen-{compressed}"));
            let profile = made_up_profile(&root, compressed);
            assert_eq!(zen_profile(&root).unwrap(), profile);
            let (d, teams) = read_zen(&profile, &root.join("copies")).unwrap();
            assert_eq!(d, "xoxd-abc%2Bdef%2F%3D");
            assert_eq!(
                teams.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
                ["T0BBB", "T0AAA"]
            );
            let made_up = &teams[1];
            assert_eq!(
                (made_up.host(), made_up.domain.as_str()),
                ("madeup.slack.com".to_string(), "madeup")
            );
            assert_eq!(
                (made_up.token.as_str(), made_up.user_id.as_str()),
                ("xoxc-1-2-3-abc", "U0ME")
            );
            assert_eq!(made_up.icon, "https://a/88.png");
            assert_eq!(
                (teams[0].domain.as_str(), teams[0].icon.as_str()),
                ("another", "https://b/i.png")
            );
            // the copies are gone again, also when reading fails
            assert!(
                std::fs::read_dir(root.join("copies"))
                    .unwrap()
                    .next()
                    .is_none()
            );
            std::fs::write(
                profile.join("storage/default/https+++app.slack.com/ls/data.sqlite"),
                b"not a database",
            )
            .unwrap();
            assert!(read_zen(&profile, &root.join("copies")).is_err());
            assert!(
                std::fs::read_dir(root.join("copies"))
                    .unwrap()
                    .next()
                    .is_none()
            );
            let _ = std::fs::remove_dir_all(&root);
        }
    }

    #[test]
    fn profiles_ini_without_an_install_section() {
        let ini = "[Profile0]\nName=a\nPath=Profiles/a\n\n[Profile1]\nName=b\nPath=Profiles/b\nDefault=1\n";
        assert_eq!(default_profile(ini).as_deref(), Some("Profiles/b"));
        assert_eq!(
            default_profile("[Profile0]\nPath=only\n").as_deref(),
            Some("only")
        );
        assert_eq!(default_profile("[General]\nVersion=2\n"), None);
    }

    #[test]
    fn a_token_in_the_workspaces_page() {
        let page = r#"<script>var boot_data = {"api_token":"xoxc-1234-5678-9012-abcdef","other":1};</script>"#;
        assert_eq!(
            token_in_page(page).as_deref(),
            Some("xoxc-1234-5678-9012-abcdef")
        );
        assert_eq!(token_in_page(r#"<a href="/signin">Sign in</a>"#), None);
        assert_eq!(token_in_page(r#""api_token":"xoxc-<script>""#), None);
    }

    #[test]
    fn the_session_file_is_yours_alone() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = scratch("session");
        let team = Team {
            id: "T1".into(),
            name: "W".into(),
            url: "https://w.slack.com/".into(),
            domain: "w".into(),
            token: "xoxc-1".into(),
            ..Team::default()
        };
        let session = Session::of(&team, "xoxd-1");
        session.save(&dir).unwrap();
        assert_eq!(Session::load(&dir), Some(session.clone()));
        assert_eq!(
            std::fs::metadata(dir.join(FILE))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        assert_eq!(session.host(), "w.slack.com");
        Session::forget(&dir).unwrap();
        assert_eq!(Session::load(&dir), None);
        Session::forget(&dir).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
