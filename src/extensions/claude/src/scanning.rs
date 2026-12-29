use std::collections::BTreeMap;
use std::collections::HashMap;
use std::mem;
use std::path::Path;
use std::path::PathBuf;

use anyhow::Context;
use mars_ext::util::now_s;
use mars_ext::util::process_exit;
use mars_ext::util::send_if_listening;

use super::Watcher;
use super::awake::LID_TOPIC;
use super::claude_code::Heard;
use super::claude_code::InUse;
use super::files;
use super::session::Session;
use super::session::Status;
use super::session::one_per_chat;
use super::view;

const SEEN_WHEN_FIRST_NOTICED_DONE_FOR_S: f64 = 30.0 * 60.0;
const NOTICED_BUT_NEVER_SEEN: f64 = 0.0;

impl Watcher {
    pub(super) fn busy_here(&self) -> usize {
        self.list
            .iter()
            .filter(|s| s.host.is_empty() && s.status == Status::Busy)
            .count()
    }

    pub(super) async fn refresh_awake(&mut self) {
        let why = view::busy_text(self.busy_here());
        self.awake.held_for(why).await;
    }

    pub(super) async fn lid_changed(&mut self) {
        let opened = (self.core_topics.get(LID_TOPIC))
            .is_some_and(|lid| self.awake.lid_seen(lid["shut"] == true));
        let lid_awake_ended = opened && self.awake.lid_awake();
        if lid_awake_ended && let Err(error) = self.awake.set_lid_awake(false) {
            log::warn!("claude: lid-awake: {error}");
        }
        self.refresh_awake().await;
        if lid_awake_ended {
            self.publish().await;
        }
    }

    pub(super) async fn reload_seen(&mut self) {
        let path = self.paths.seen.clone();
        self.seen = tokio::task::spawn_blocking(move || files::read_seen(&path))
            .await
            .unwrap_or_default();
    }

    pub(super) async fn remember_seen(&mut self, read: Vec<(String, f64)>) -> anyhow::Result<()> {
        if read.is_empty() {
            return Ok(());
        }
        self.seen.extend(read);
        for session in &mut self.list {
            session.unseen = unseen(session, &self.seen);
        }
        self.list.sort_by(Session::order);
        self.save_seen().await
    }

    async fn save_seen(&self) -> anyhow::Result<()> {
        let (path, seen) = (self.paths.seen.clone(), self.seen.clone());
        tokio::task::spawn_blocking(move || {
            files::write_seen(&path, &seen).with_context(|| format!("writing {}", path.display()))
        })
        .await?
    }

    pub(super) fn note_status(&mut self, session: &mut Session, now: f64) {
        let was = self.last_status.get(&session.id).copied();
        let left_own_menu = self.own_menus.remove(&session.id);
        let in_own_menu = was == Some(Status::Idle) && session.has_a_dialog_open();
        if in_own_menu {
            session.status = Status::Idle;
            session.waiting_for.clear();
            self.own_menus.insert(session.id.clone());
        }
        let first_noticed = !self.seen.contains_key(&session.id);
        let long_done = now - session.since > SEEN_WHEN_FIRST_NOTICED_DONE_FOR_S;
        let read = in_own_menu
            || left_own_menu
            || self.looked_at.as_ref() == Some(&session.id)
            || (first_noticed && long_done);
        if read && session.status == Status::Idle {
            self.seen.insert(session.id.clone(), session.since);
        } else if first_noticed {
            self.seen.insert(session.id.clone(), NOTICED_BUT_NEVER_SEEN);
        }
        session.unseen = unseen(session, &self.seen);
        if was.is_none_or(|was| was == session.status) {
            return;
        }
        if session.status == Status::Idle && session.host.is_empty() {
            self.claude_code.tell(Heard::TurnEnded);
        }
        self.needed_you += u64::from(session.needs_you());
        self.questions += u64::from(session.status == Status::Waiting);
    }

    pub(super) async fn rescan(&mut self) {
        let dir = self.paths.sessions.clone();
        let before: HashMap<i32, Session> = mem::take(&mut self.list)
            .into_iter()
            .filter(|s| s.host.is_empty())
            .map(|s| (s.pid, s))
            .collect();
        let Ok(found) =
            tokio::task::spawn_blocking(move || files::read_sessions(&dir, before)).await
        else {
            return;
        };
        let now = now_s();
        let mut list: Vec<Session> = found
            .into_values()
            .filter(|session| self.paths.own != Path::new(&session.cwd))
            .collect();
        list.extend(self.remotes.sessions());
        let mut list = one_per_chat(list);
        let seen_before = self.seen.clone();
        for session in &mut list {
            self.note_status(session, now);
        }
        self.last_status = list.iter().map(|s| (s.id.clone(), s.status)).collect();
        self.own_menus
            .retain(|id| self.last_status.contains_key(id));
        list.sort_by(Session::order);
        self.list = list;
        if self.seen != seen_before
            && let Err(error) = self.save_seen().await
        {
            log::warn!("claude: {error:#}");
        }
        self.claude_code.tell(Heard::InUse(self.folders_in_use()));
        self.refresh_awake().await;
        self.wait_for_exits();
        self.titles.keep(&self.list);
        self.publish().await;
    }

    fn folders_in_use(&self) -> Vec<InUse> {
        let mut from_afar: BTreeMap<PathBuf, usize> = BTreeMap::new();
        for session in self.list.iter().filter(|s| s.host.is_empty()) {
            let count = from_afar.entry(PathBuf::from(&session.cwd)).or_default();
            *count += usize::from(session.started_from_afar());
        }
        from_afar
            .into_iter()
            .map(|(folder, from_afar)| InUse { folder, from_afar })
            .collect()
    }

    pub(super) fn wait_for_exits(&mut self) {
        let live: Vec<i32> = self
            .list
            .iter()
            .filter(|s| s.host.is_empty())
            .map(|s| s.pid)
            .collect();
        self.exit_waits.retain(|pid, wait| {
            let keep = live.contains(pid);
            if !keep {
                wait.abort();
            }
            keep
        });
        for pid in live {
            if self.exit_waits.contains_key(&pid) {
                continue;
            }
            let Ok(fd) = process_exit(pid.cast_unsigned()) else {
                continue;
            };
            let exits = self.exits_tx.clone();
            let wait = tokio::spawn(async move {
                if fd.readable().await.is_ok() {
                    send_if_listening(&exits, pid);
                }
            });
            self.exit_waits.insert(pid, wait);
        }
    }
}

pub(super) fn unseen(session: &Session, seen: &HashMap<String, f64>) -> bool {
    session.status == Status::Idle
        && !session.fresh()
        && seen
            .get(&session.id)
            .is_none_or(|seen_at| *seen_at < session.since)
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;
    use std::process;

    use serde_json::json;
    use tokio::net::UnixStream;

    use super::*;
    use crate::places::Places;

    const NOW_S: f64 = 1_700_000_100.0;

    fn places() -> Places {
        let dir = env::temp_dir().join(format!("mars-ext-claude-scanning-{}", process::id()));
        Places {
            claude_config: dir.join("claude"),
            claude_json: dir.join("claude.json"),
            remote_folders: dir.join("remote-folders.json"),
            home: dir.join("home"),
            state: dir.join("state"),
            runtime: dir,
            data_dirs: Vec::new(),
            program_dirs: Vec::new(),
        }
    }

    fn just_finished(id: &str) -> Session {
        Session::parse(&json!({"pid": 1, "sessionId": id, "status": "idle",
            "startedAt": 1_700_000_000_000_i64, "statusUpdatedAt": 1_700_000_099_000_i64}))
        .expect("a session file with a pid")
    }

    #[tokio::test]
    async fn a_turn_that_ends_in_front_of_you_is_read_and_not_news() {
        let places = places();
        let (ours, _theirs) = UnixStream::pair().expect("a socket pair");
        let (core, _events) = mars_ext::connect(ours);
        let mut watcher = Watcher::new(core, &places).expect("a watcher");
        for id in ["in-front", "elsewhere"] {
            watcher.last_status.insert(id.into(), Status::Busy);
        }
        watcher.looked_at = Some("in-front".into());

        let mut in_front = just_finished("in-front");
        watcher.note_status(&mut in_front, NOW_S);
        assert!(!in_front.unseen);
        assert_eq!(watcher.needed_you, 0);

        let mut elsewhere = just_finished("elsewhere");
        watcher.note_status(&mut elsewhere, NOW_S);
        assert!(elsewhere.unseen);
        assert_eq!(watcher.needed_you, 1);
        fs::remove_dir_all(&places.runtime).ok();
    }
}
