use std::collections::BTreeMap;
use std::collections::HashMap;
use std::mem;
use std::path::Path;
use std::path::PathBuf;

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
        let from_file = tokio::task::spawn_blocking(move || files::read_seen(&path))
            .await
            .unwrap_or_default();
        let mut seen = self.auto_seen.clone();
        seen.extend(from_file);
        self.seen = seen;
        for session in &mut self.list {
            session.unseen = unseen(session, &self.seen);
        }
        self.list.sort_by(Session::order);
    }

    pub(super) fn note_status(&mut self, session: &mut Session, now: f64) {
        let was = self.last_status.get(&session.id).copied();
        let long_done_when_first_noticed = was.is_none()
            && !self.seen.contains_key(&session.id)
            && session.status == Status::Idle
            && now - session.since > SEEN_WHEN_FIRST_NOTICED_DONE_FOR_S;
        if long_done_when_first_noticed {
            self.seen.insert(session.id.clone(), session.since);
            self.auto_seen.insert(session.id.clone(), session.since);
        }
        session.unseen = unseen(session, &self.seen);
        if was.is_some_and(|was| was != session.status) && session.needs_you() {
            self.needed_you += 1;
            if session.status == Status::Idle && session.host.is_empty() {
                self.claude_code.tell(Heard::TurnEnded);
            }
            self.questions += u64::from(session.status == Status::Waiting);
        }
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
        for session in &mut list {
            self.note_status(session, now);
        }
        self.last_status = list.iter().map(|s| (s.id.clone(), s.status)).collect();
        list.sort_by(Session::order);
        self.list = list;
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
        && seen.get(&session.id) != Some(&session.since)
}
