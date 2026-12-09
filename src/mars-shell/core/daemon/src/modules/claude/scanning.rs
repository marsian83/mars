use std::collections::HashMap;
use std::mem;

use rustix::process::Pid;
use rustix::process::PidfdFlags;

use super::Watcher;
use super::files;
use super::session::Session;
use super::session::Status;
use super::view;
use crate::util::send_if_listening;

const SEEN_WHEN_FIRST_NOTICED_DONE_FOR_S: f64 = 30.0 * 60.0;

impl Watcher {
    pub(super) fn busy_here(&self) -> usize {
        self.list
            .iter()
            .filter(|s| s.host.is_empty() && s.status == Status::Busy)
            .count()
    }

    pub(super) fn grace_over(&mut self) {
        let busy_here = self.busy_here();
        self.awake.grace_over(&self.ctx, busy_here);
    }

    pub(super) fn refresh_awake(&mut self) {
        let busy_here = self.busy_here();
        self.awake.update(busy_here, view::busy_text(busy_here));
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
        let now = crate::util::now_s();
        let mut list: Vec<Session> = found.into_values().collect();
        list.extend(self.remotes.sessions());
        for session in &mut list {
            self.note_status(session, now);
        }
        self.last_status = list.iter().map(|s| (s.id.clone(), s.status)).collect();
        list.sort_by(Session::order);
        self.list = list;
        self.refresh_awake();
        self.wait_for_exits();
        self.titles.keep(&self.list);
        self.publish().await;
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
            let Some(fd) = Pid::from_raw(pid)
                .and_then(|raw| rustix::process::pidfd_open(raw, PidfdFlags::empty()).ok())
                .and_then(|fd| crate::util::readable_fd(fd).ok())
            else {
                continue;
            };
            let exits = self.exits_tx.clone();
            let wait = self.ctx.spawn(async move {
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
