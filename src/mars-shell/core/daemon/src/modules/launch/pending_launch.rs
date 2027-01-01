use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;

use super::app_identity::AppIdentity;
use super::commands::{Asked, Started};
use crate::util;
use crate::util::icon_rect::IconRect;

pub(super) const STARTING_TEXT_AFTER: Duration = Duration::from_secs(3);
pub(super) const GIVE_UP_AFTER: Duration = Duration::from_secs(12);
pub(super) const GAVE_UP_HOLD: Duration = Duration::from_millis(1600);
pub(super) const EXIT_GRACE: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Waiting,
    Starting,
    GaveUp,
}

impl Phase {
    fn word(self) -> &'static str {
        match self {
            Phase::Waiting => "waiting",
            Phase::Starting => "starting",
            Phase::GaveUp => "gave_up",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AppWas {
    Closed,
    Open,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fate {
    Keep,
    Remove,
}

#[derive(Debug)]
pub(super) struct PendingLaunch {
    pub token: String,
    desktop_id: String,
    processes: Vec<String>,
    pid: Option<u32>,
    pub unit: Option<String>,
    pub asked: Asked,
    pub app_was: AppWas,
    started_at_ms: i64,
    pub identity: AppIdentity,
    pub from: Option<IconRect>,
    pub place: Option<String>,
    started: Instant,
    pub phase: Phase,
    pub reserved: bool,
    pub card_shown: bool,
    gave_up_at: Option<Instant>,
    exit_grace_ends: Option<Instant>,
}

impl PendingLaunch {
    pub(super) fn new(
        started: Started,
        identity: AppIdentity,
        open_classes: &[String],
        now: Instant,
    ) -> PendingLaunch {
        let app_was = if has_class_among(&identity, open_classes) {
            AppWas::Open
        } else {
            AppWas::Closed
        };
        let processes = if started.pid.is_some() {
            vec![started.token.clone()]
        } else {
            Vec::new()
        };
        PendingLaunch {
            processes,
            token: started.token,
            desktop_id: started.desktop_id,
            pid: started.pid,
            unit: started.unit,
            asked: started.asked,
            app_was,
            started_at_ms: started.at_ms,
            identity,
            from: started.from,
            place: started.place,
            started: now,
            phase: Phase::Waiting,
            reserved: false,
            card_shown: false,
            gave_up_at: None,
            exit_grace_ends: None,
        }
    }

    pub(super) fn desktop_id(&self) -> &str {
        &self.desktop_id
    }

    pub(super) fn is_waiting_for(&self, desktop_id: &str) -> bool {
        self.desktop_id == desktop_id && self.phase != Phase::GaveUp
    }

    pub(super) fn handed_on_to(&mut self, later: PendingLaunch) {
        self.pid = later.pid.or(self.pid);
        self.unit = later.unit.or_else(|| self.unit.take());
        self.processes.extend(later.processes);
        self.exit_grace_ends = None;
    }

    pub(super) fn follows(&self, process: &str) -> bool {
        self.processes.iter().any(|followed| followed == process)
    }

    pub(super) fn forget_process(&mut self, process: &str) {
        self.processes.retain(|followed| followed != process);
    }

    pub(super) fn has_processes(&self) -> bool {
        !self.processes.is_empty()
    }

    pub(super) fn caption(&self) -> Option<String> {
        if self.identity.mars {
            return None;
        }
        let name = &self.identity.name;
        match self.phase {
            Phase::Waiting => None,
            Phase::Starting => Some(format!("{name} is starting")),
            Phase::GaveUp => Some(format!("{name} didn't open a window")),
        }
    }

    pub(super) fn has_window_among(&self, open_classes: &[String]) -> bool {
        has_class_among(&self.identity, open_classes)
    }

    pub(super) fn exits_tell_the_outcome(&self) -> bool {
        self.app_was == AppWas::Closed
    }

    pub(super) fn process_exited(&mut self, now: Instant) {
        if self.phase != Phase::GaveUp {
            self.exit_grace_ends = Some(now + EXIT_GRACE);
        }
    }

    pub(super) fn log_first_window(&self) {
        let waited_ms = util::now_ms().saturating_sub(self.started_at_ms).max(0);
        let card = if self.card_shown {
            "card shown"
        } else {
            "no card"
        };
        log::info!(
            "{}: first window after {waited_ms} ms ({card})",
            self.identity.name
        );
    }

    pub(super) fn next_deadline(&self) -> Instant {
        if let Some(gave_up_at) = self.gave_up_at {
            return gave_up_at + GAVE_UP_HOLD;
        }
        let mut deadline = self.started + GIVE_UP_AFTER;
        if self.phase == Phase::Waiting && !self.identity.mars {
            deadline = self.started + STARTING_TEXT_AFTER;
        }
        match self.exit_grace_ends {
            Some(grace_ends) => deadline.min(grace_ends),
            None => deadline,
        }
    }

    pub(super) fn advance(&mut self, now: Instant) -> Fate {
        if let Some(gave_up_at) = self.gave_up_at {
            return if now >= gave_up_at + GAVE_UP_HOLD {
                Fate::Remove
            } else {
                Fate::Keep
            };
        }
        let grace_over = self.exit_grace_ends.is_some_and(|ends| now >= ends);
        if now >= self.started + GIVE_UP_AFTER || grace_over {
            self.phase = Phase::GaveUp;
            self.gave_up_at = Some(now);
        } else if self.phase == Phase::Waiting
            && !self.identity.mars
            && now >= self.started + STARTING_TEXT_AFTER
        {
            self.phase = Phase::Starting;
        }
        Fate::Keep
    }

    pub(super) fn row(&self) -> Value {
        json!({
            "id": self.token,
            "desktop_id": self.desktop_id,
            "name": self.identity.name,
            "started_at_ms": self.started_at_ms,
            "pid": self.pid,
            "mars": self.identity.mars,
            "class_hint": self.identity.class_hint,
            "icon_path": self.identity.icon_path,
            "phase": self.phase.word(),
        })
    }
}

fn has_class_among(identity: &AppIdentity, open_classes: &[String]) -> bool {
    open_classes
        .iter()
        .any(|class| identity.classes.contains(class))
}

#[cfg(test)]
pub(super) fn sample(token: &str, mars: bool, classes: &[&str]) -> (Started, AppIdentity) {
    let started = Started {
        token: token.into(),
        desktop_id: format!("{token}.desktop"),
        pid: Some(1),
        unit: Some(format!("app-Hyprland-sample-{token}.scope")),
        asked: Asked::AnyWindow,
        at_ms: 0,
        from: None,
        place: None,
    };
    let identity = AppIdentity {
        name: "Sample".into(),
        mars,
        class_hint: classes[0].into(),
        classes: classes.iter().map(ToString::to_string).collect(),
        icon_path: None,
    };
    (started, identity)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch(mars: bool) -> (PendingLaunch, Instant) {
        let start = Instant::now();
        let (started, identity) = sample("t", mars, &["sample"]);
        (PendingLaunch::new(started, identity, &[], start), start)
    }

    #[test]
    fn an_app_waits_then_shows_text_then_gives_up_then_goes() {
        let (mut pending, start) = launch(false);
        assert_eq!(pending.phase, Phase::Waiting);
        assert_eq!(pending.next_deadline(), start + STARTING_TEXT_AFTER);
        pending.advance(start + STARTING_TEXT_AFTER - Duration::from_millis(1));
        assert_eq!(pending.phase, Phase::Waiting);
        pending.advance(start + STARTING_TEXT_AFTER);
        assert_eq!(pending.phase, Phase::Starting);
        assert_eq!(pending.next_deadline(), start + GIVE_UP_AFTER);
        pending.advance(start + GIVE_UP_AFTER);
        assert_eq!(pending.phase, Phase::GaveUp);
        let gave_up = start + GIVE_UP_AFTER;
        assert_eq!(pending.next_deadline(), gave_up + GAVE_UP_HOLD);
        assert_eq!(pending.advance(gave_up + GAVE_UP_HOLD / 2), Fate::Keep);
        assert_eq!(pending.advance(gave_up + GAVE_UP_HOLD), Fate::Remove);
    }

    #[test]
    fn a_mars_window_never_reaches_the_starting_phase() {
        let (mut pending, start) = launch(true);
        assert_eq!(pending.next_deadline(), start + GIVE_UP_AFTER);
        pending.advance(start + STARTING_TEXT_AFTER);
        assert_eq!(pending.phase, Phase::Waiting);
        pending.advance(start + GIVE_UP_AFTER);
        assert_eq!(pending.phase, Phase::GaveUp);
    }

    #[test]
    fn a_late_tick_goes_straight_to_gave_up() {
        let (mut pending, start) = launch(false);
        pending.advance(start + GIVE_UP_AFTER + Duration::from_secs(1));
        assert_eq!(pending.phase, Phase::GaveUp);
    }

    #[test]
    fn an_exit_gives_up_after_the_grace_unless_a_window_comes() {
        let (mut pending, start) = launch(false);
        let exit = start + Duration::from_millis(500);
        pending.process_exited(exit);
        assert_eq!(pending.next_deadline(), exit + EXIT_GRACE);
        pending.advance(exit + EXIT_GRACE - Duration::from_millis(1));
        assert_ne!(pending.phase, Phase::GaveUp);
        pending.advance(exit + EXIT_GRACE);
        assert_eq!(pending.phase, Phase::GaveUp);
    }

    #[test]
    fn an_exit_after_giving_up_changes_nothing() {
        let (mut pending, start) = launch(false);
        pending.advance(start + GIVE_UP_AFTER);
        let deadline = pending.next_deadline();
        pending.process_exited(start + GIVE_UP_AFTER);
        assert_eq!(pending.next_deadline(), deadline);
    }

    #[test]
    fn a_launch_without_a_process_follows_none_and_joins_without_losing_the_scope() {
        let (mut pending, _) = launch(false);
        let (mut activated, identity) = sample("bus", false, &["sample"]);
        activated.pid = None;
        activated.unit = None;
        let activated = PendingLaunch::new(activated, identity, &[], Instant::now());
        assert!(!activated.has_processes());
        assert_eq!(activated.row()["pid"], Value::Null);
        pending.handed_on_to(activated);
        assert_eq!(pending.unit.as_deref(), Some("app-Hyprland-sample-t.scope"));
        assert_eq!(pending.row()["pid"], 1);
        assert!(pending.follows("t"));
        assert!(!pending.follows("bus"));
    }

    #[test]
    fn a_row_names_the_phase() {
        let (mut pending, start) = launch(false);
        assert_eq!(pending.row()["phase"], "waiting");
        pending.advance(start + STARTING_TEXT_AFTER);
        assert_eq!(pending.row()["phase"], "starting");
        assert_eq!(pending.row()["id"], "t");
    }
}
