use std::env;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::net::UnixStream;
use tokio::sync::mpsc;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::JoinSet;
use tokio::time;

use super::apps;
use crate::hub::Hub;
use crate::mailbox::CmdError;
use crate::module::Ctx;
use crate::modules::hypr;
use crate::options::Profile;
use crate::util::send_if_listening;
use crate::util::xdg;

pub(super) const FOCUS_TAB: &str = "launcher.focus_tab";
const TEST_TABS_FOLDER: &str = "MARS_CORE_ZEN_TABS";
const SOCKET_SUFFIX: &str = ".sock";
const ANSWER_TIMEOUT: Duration = Duration::from_millis(500);
const LONGEST_ANSWER_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize)]
pub(super) struct Tab {
    #[serde(skip)]
    pub zen: u32,
    pub id: String,
    #[serde(default)]
    pub title: Option<String>,
    pub url: String,
    #[serde(default)]
    pub space: Option<String>,
    #[serde(default)]
    pub selected: bool,
    #[serde(default)]
    pub last_used: f64,
}

#[derive(Deserialize)]
struct TabsAnswer {
    tabs: Vec<Tab>,
}

#[derive(Deserialize)]
struct FocusAnswer {
    ok: bool,
    #[serde(default)]
    title: Option<String>,
}

pub(super) struct TabsArrived {
    opening: u64,
    tabs: Vec<Tab>,
}

enum Held {
    NotAsked,
    Asking,
    Answered(Vec<Tab>),
}

pub(super) struct OpenTabs {
    folder: Option<PathBuf>,
    held: Held,
    opening: u64,
    arrived_sender: UnboundedSender<TabsArrived>,
    pub arrived: UnboundedReceiver<TabsArrived>,
}

#[must_use]
pub(super) fn tabs_folder(profile: Profile) -> Option<PathBuf> {
    let folder = match profile {
        Profile::Test => env::var_os(TEST_TABS_FOLDER).map(PathBuf::from),
        Profile::Live | Profile::Dev => Some(xdg::runtime().join("mars-browser").join("zen")),
    };
    folder.filter(|folder| !folder.as_os_str().is_empty())
}

impl OpenTabs {
    #[must_use]
    pub(super) fn new(folder: Option<PathBuf>) -> OpenTabs {
        let (arrived_sender, arrived) = mpsc::unbounded_channel();
        OpenTabs {
            folder,
            held: Held::NotAsked,
            opening: 0,
            arrived_sender,
            arrived,
        }
    }

    #[must_use]
    pub(super) fn tabs(&self) -> &[Tab] {
        match &self.held {
            Held::Answered(tabs) => tabs,
            Held::NotAsked | Held::Asking => &[],
        }
    }

    #[must_use]
    pub(super) fn is_asking(&self) -> bool {
        matches!(self.held, Held::Asking)
    }

    #[must_use]
    pub(super) fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    pub(super) fn close(&mut self) {
        self.opening += 1;
        self.held = Held::NotAsked;
    }

    pub(super) fn ask_once(&mut self, ctx: &Ctx) {
        let Some(folder) = self.folder.clone() else {
            return;
        };
        if !matches!(self.held, Held::NotAsked) {
            return;
        }
        self.held = Held::Asking;
        let opening = self.opening;
        let arrived = self.arrived_sender.clone();
        ctx.spawn(async move {
            let tabs = open_tabs(folder).await;
            send_if_listening(&arrived, TabsArrived { opening, tabs });
        });
    }

    pub(super) fn take(&mut self, arrived: TabsArrived) {
        if arrived.opening == self.opening {
            self.held = Held::Answered(arrived.tabs);
        }
    }
}

async fn open_tabs(folder: PathBuf) -> Vec<Tab> {
    let sockets = tokio::task::spawn_blocking(move || zen_sockets(&folder))
        .await
        .expect("listing the Zen sockets doesn't panic");
    let mut asked = JoinSet::new();
    for (zen, socket) in sockets {
        asked.spawn(async move {
            let answer: Option<TabsAnswer> = answer_of(&socket, "tabs\n").await;
            let tabs = answer.map(|answer| answer.tabs).unwrap_or_default();
            tabs.into_iter()
                .map(|tab| Tab { zen, ..tab })
                .collect::<Vec<Tab>>()
        });
    }
    let mut tabs = Vec::new();
    while let Some(Ok(answered)) = asked.join_next().await {
        tabs.extend(answered);
    }
    tabs
}

fn zen_sockets(folder: &Path) -> Vec<(u32, PathBuf)> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_name()?.to_str()?;
            let zen: u32 = name.strip_suffix(SOCKET_SUFFIX)?.parse().ok()?;
            Some((zen, path))
        })
        .collect()
}

async fn answer_of<T: DeserializeOwned>(socket: &Path, request: &str) -> Option<T> {
    let line = time::timeout(ANSWER_TIMEOUT, answer_line(socket, request))
        .await
        .ok()?
        .ok()?;
    serde_json::from_str(&line).ok()
}

async fn answer_line(socket: &Path, request: &str) -> io::Result<String> {
    let mut stream = UnixStream::connect(socket).await?;
    stream.write_all(request.as_bytes()).await?;
    let mut line = String::new();
    BufReader::new(stream.take(LONGEST_ANSWER_BYTES))
        .read_line(&mut line)
        .await?;
    Ok(line)
}

pub(super) async fn switch_to(hub: Hub, folder: PathBuf, args: Value) -> Result<Value, CmdError> {
    let zen = args
        .get("zen")
        .and_then(Value::as_u64)
        .and_then(|zen| u32::try_from(zen).ok())
        .ok_or_else(|| CmdError::bad_request("zen: the Zen process's pid".into()))?;
    let tab = args
        .get("tab")
        .and_then(Value::as_str)
        .ok_or_else(|| CmdError::bad_request("tab: the tab's id".into()))?;
    let socket = folder.join(format!("{zen}{SOCKET_SUFFIX}"));
    let answer: Option<FocusAnswer> = answer_of(&socket, &format!("focus {tab}\n")).await;
    let Some(FocusAnswer { ok: true, title }) = answer else {
        return Err(CmdError::new(
            "failed",
            "Zen didn't switch to the tab".into(),
        ));
    };
    let clients = hypr::socket::query("clients")
        .await
        .map_err(|error| CmdError::new("failed", format!("Hyprland: {error}")))?;
    let address = zen_window(&clients, zen, title.as_deref().unwrap_or(""))
        .ok_or_else(|| CmdError::not_found("no window of that Zen shows the tab".into()))?;
    hub.ask("hypr.focus_window", json!({"address": address}))
        .await
        .unwrap_or_else(|_| Err(CmdError::new("internal", "no answer".into())))
}

fn zen_window(clients: &Value, zen: u32, title: &str) -> Option<String> {
    let windows: Vec<Value> = apps::windows_of(clients)
        .into_iter()
        .filter(|client| client.get("pid").and_then(Value::as_u64) == Some(u64::from(zen)))
        .collect();
    let window = windows
        .iter()
        .find(|client| client.get("title").and_then(Value::as_str) == Some(title))
        .or_else(|| windows.first())?;
    window
        .get("address")
        .and_then(Value::as_str)
        .map(String::from)
}
