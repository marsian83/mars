use std::mem;
use std::process::Command;

use mars_ext::Failure;
use mars_ext::util::spawn_detached;
use serde_json::Value;
use serde_json::json;

use super::Watcher;
use super::files;
use super::jump;
use super::jump::CLIENTS_TOPIC;
use super::paths::SEEN_FILE_NAME;
use super::session::Session;
use super::session::Status;

const CODE_PROGRAM: &str = "code";
const FOCUS_WINDOW: &str = "hypr.focus_window";
const OPEN_PAGE: &str = "spawn.open";

impl Watcher {
    pub(super) async fn command(&mut self, op: &str, args: &Value) -> Result<Value, Failure> {
        match op {
            "jump" => self.jump(args).await,
            "mark_seen" => self.mark_seen(args).await,
            "later" => Ok(self.later()),
            "lid_awake" => self.arm_lid(args).await,
            _ => Err(Failure::new("unknown", format!("no command {op}"))),
        }
    }

    async fn jump(&mut self, args: &Value) -> Result<Value, Failure> {
        let id = args
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| Failure::new("bad_request", "id: a session's id"))?;
        let Some(session) = self.list.iter().find(|s| s.id == id).cloned() else {
            return Ok(json!({"found": false}));
        };
        let Some(window) = self.window_of(&session).await else {
            let opened = self.open_web_page(&session).await;
            return Ok(json!({"found": opened}));
        };
        self.popup.went_to(&session);
        self.publish_popup();
        let focus = json!({ "address": window.address });
        if let Err(failure) = self.core.call(FOCUS_WINDOW, focus).await {
            log::warn!("focusing {}: {}", window.address, failure.msg);
        }
        let reaches = jump::link_reaches(&window, &self.paths.runtime);
        if session.in_vscode() && !session.id.is_empty() && reaches {
            let mut open = Command::new(CODE_PROGRAM);
            open.arg("--open-url").arg(jump::open_link(&session.id));
            if let Err(error) = spawn_detached(open) {
                log::warn!("starting {CODE_PROGRAM}: {error}");
            }
        }
        Ok(json!({"found": true}))
    }

    async fn open_web_page(&mut self, session: &Session) -> bool {
        let Some(page) = session.web_page() else {
            return false;
        };
        if let Err(failure) = self.core.call(OPEN_PAGE, json!({"uri": page})).await {
            log::warn!("opening {page}: {}", failure.msg);
            return false;
        }
        self.popup.went_to(session);
        self.publish_popup();
        true
    }

    async fn window_of(&mut self, session: &Session) -> Option<jump::Window> {
        let session = session.clone();
        let projects = self.paths.projects.clone();
        let home = self.paths.home.clone();
        let mut titles = mem::take(&mut self.titles);
        let remote = self.remotes.tail(&session.host, &session.id);
        let clients = self
            .core_topics
            .get(CLIENTS_TOPIC)
            .cloned()
            .unwrap_or(Value::Null);
        let (titles, window) = tokio::task::spawn_blocking(move || {
            let title = titles.describe(&projects, &session, remote.as_ref()).title;
            let window = jump::window_for(&session, &title, &clients, &home);
            (titles, window)
        })
        .await
        .ok()?;
        self.titles = titles;
        window
    }

    fn later(&mut self) -> Value {
        self.popup.later();
        self.publish_popup();
        json!({})
    }

    async fn mark_seen(&mut self, args: &Value) -> Result<Value, Failure> {
        let ids: Vec<&str> = args
            .get("ids")
            .and_then(Value::as_array)
            .ok_or_else(|| Failure::new("bad_request", "ids: session ids"))?
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let looked_at: Vec<(String, f64)> = self
            .list
            .iter()
            .filter(|s| ids.contains(&s.id.as_str()) && s.status == Status::Idle)
            .filter(|s| self.seen.get(&s.id) != Some(&s.since))
            .map(|s| (s.id.clone(), s.since))
            .collect();
        if looked_at.is_empty() {
            return Ok(json!({}));
        }
        self.seen.extend(looked_at);
        let live: Vec<&str> = self.list.iter().map(|s| s.id.as_str()).collect();
        self.seen.retain(|id, _| live.contains(&id.as_str()));
        let (path, seen) = (self.paths.seen.clone(), self.seen.clone());
        let written = tokio::task::spawn_blocking(move || files::write_seen(&path, &seen)).await;
        for session in &mut self.list {
            session.unseen = super::unseen(session, &self.seen);
        }
        self.list.sort_by(Session::order);
        self.publish().await;
        match written {
            Ok(Ok(())) => Ok(json!({})),
            Ok(Err(error)) => Err(Failure::new("failed", format!("{SEEN_FILE_NAME}: {error}"))),
            Err(error) => Err(Failure::new("failed", format!("{SEEN_FILE_NAME}: {error}"))),
        }
    }

    async fn arm_lid(&mut self, args: &Value) -> Result<Value, Failure> {
        let on = args
            .get("on")
            .and_then(Value::as_bool)
            .ok_or_else(|| Failure::new("bad_request", "on: true or false"))?;
        self.awake
            .set_lid_awake(on)
            .map_err(|error| Failure::new("failed", format!("lid-awake: {error}")))?;
        self.refresh_awake().await;
        self.publish().await;
        Ok(json!({}))
    }
}
