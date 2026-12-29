use std::collections::HashMap;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;
use tokio::sync::mpsc;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::JoinHandle;

use super::jump;
use super::link::Message;
use super::link::RemoteFile;
use super::link::keep_link;
use super::session::Session;
use super::session::shown_in_list;

const SESSION_ID_KEY: &str = r#""sessionId":""#;

#[derive(Clone, Debug)]
pub(super) struct RemoteTail {
    pub version: u64,
    pub lines: Arc<[u8]>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Effect {
    Nothing,
    SessionsChanged,
    TailChanged,
}

struct Link {
    task: JoinHandle<()>,
    files: Vec<RemoteFile>,
    tails: HashMap<String, RemoteTail>,
}

pub(super) struct Remotes {
    user_config: PathBuf,
    links: HashMap<String, Link>,
    next_version: u64,
    messages_to_self: UnboundedSender<Message>,
    pub messages: UnboundedReceiver<Message>,
}

impl Remotes {
    pub(super) fn new(user_config: PathBuf) -> Remotes {
        let (messages_to_self, messages) = mpsc::unbounded_channel();
        Remotes {
            user_config,
            links: HashMap::new(),
            next_version: 1,
            messages_to_self,
            messages,
        }
    }

    pub(super) fn look(&mut self, clients: &Value) -> Effect {
        let mut hosts = HashSet::new();
        for window in clients.as_array().into_iter().flatten() {
            let host = jump::remote_host(jump::window_title(window));
            if jump::is_vscode(window) && !host.is_empty() && !host.starts_with('-') {
                hosts.insert(host);
            }
        }
        let mut effect = Effect::Nothing;
        self.links.retain(|host, link| {
            let keep = hosts.contains(host);
            if !keep {
                link.task.abort();
                if !link.files.is_empty() {
                    effect = Effect::SessionsChanged;
                }
            }
            keep
        });
        for host in hosts {
            if self.links.contains_key(&host) {
                continue;
            }
            let task = tokio::spawn(keep_link(
                host.clone(),
                self.user_config.clone(),
                self.messages_to_self.clone(),
            ));
            let link = Link {
                task,
                files: Vec::new(),
                tails: HashMap::new(),
            };
            self.links.insert(host, link);
        }
        effect
    }

    pub(super) fn apply(&mut self, message: Message) -> Effect {
        match message {
            Message::Files { host, files } => {
                let Some(link) = self.links.get_mut(&host) else {
                    return Effect::Nothing;
                };
                let live: HashSet<&str> = files
                    .iter()
                    .flat_map(|file| session_ids_in(&file.body))
                    .collect();
                link.tails.retain(|id, _| live.contains(id.as_str()));
                link.files = files;
                Effect::SessionsChanged
            }
            Message::Tail { host, id, lines } => {
                let Some(link) = self.links.get_mut(&host) else {
                    return Effect::Nothing;
                };
                let version = self.next_version;
                self.next_version += 1;
                let lines = Arc::from(lines);
                match link.tails.insert(id, RemoteTail { version, lines }) {
                    Some(_) => Effect::TailChanged,
                    None => Effect::SessionsChanged,
                }
            }
            Message::Ended { host } => match self.links.get_mut(&host) {
                Some(link) if !link.files.is_empty() => {
                    link.files.clear();
                    Effect::SessionsChanged
                }
                _ => Effect::Nothing,
            },
        }
    }

    #[must_use]
    pub(super) fn sessions(&self) -> Vec<Session> {
        let files = self
            .links
            .iter()
            .flat_map(|(host, link)| link.files.iter().map(move |file| (host, file)));
        files
            .filter_map(|(host, file)| {
                let json: Value = serde_json::from_str(&file.body).ok()?;
                let mut session = Session::parse(&json)?;
                let started_there = !file.start.is_empty()
                    && (session.proc_start.is_empty() || session.proc_start == file.start);
                if !shown_in_list(&json) || !started_there {
                    return None;
                }
                session.host.clone_from(host);
                Some(session)
            })
            .collect()
    }

    #[must_use]
    pub(super) fn tail(&self, host: &str, id: &str) -> Option<RemoteTail> {
        self.links.get(host)?.tails.get(id).cloned()
    }

    pub(super) fn stop(&mut self) {
        for link in self.links.values() {
            link.task.abort();
        }
    }
}

impl Drop for Remotes {
    fn drop(&mut self) {
        self.stop();
    }
}

fn session_ids_in(body: &str) -> Vec<&str> {
    let mut ids = Vec::new();
    let mut rest = body;
    while let Some((_, after)) = rest.split_once(SESSION_ID_KEY) {
        let Some((id, more)) = after.split_once('"') else {
            break;
        };
        if !id.is_empty() {
            ids.push(id);
        }
        rest = more;
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_ids_are_found_in_a_session_file() {
        let body = r#"{"pid":1,"sessionId":"abc","x":{"sessionId":"def"}}"#;
        assert_eq!(session_ids_in(body), ["abc", "def"]);
        assert!(session_ids_in("{}").is_empty());
    }
}
