use serde_json::Value;
use tokio::time::Instant;

use super::pending_launch::{Fate, PendingLaunch};
use super::skeleton::Effect;

#[derive(Default)]
pub(super) struct Board {
    launches: Vec<PendingLaunch>,
}

impl Board {
    pub(super) fn add(&mut self, launch: PendingLaunch) {
        self.launches.push(launch);
    }

    pub(super) fn waiting_launch_of(&mut self, desktop_id: &str) -> Option<&mut PendingLaunch> {
        self.launches
            .iter_mut()
            .find(|launch| launch.is_waiting_for(desktop_id))
    }

    pub(super) fn cards_waiting_for(&self, desktop_id: &str) -> impl Iterator<Item = &str> {
        self.launches
            .iter()
            .filter(move |launch| launch.reserved && launch.is_waiting_for(desktop_id))
            .map(|launch| launch.token.as_str())
    }

    #[must_use]
    pub(super) fn window_opened(&mut self, class: &str) -> Vec<Effect> {
        let class = [class.to_lowercase()];
        let Some(at) = self
            .launches
            .iter()
            .position(|launch| launch.has_window_among(&class))
        else {
            return Vec::new();
        };
        let launch = self.launches.remove(at);
        launch.log_first_window();
        release_of(&launch).into_iter().collect()
    }

    pub(super) fn claimed(&mut self, token: &str) {
        if let Some(launch) = self.take(token) {
            launch.log_first_window();
        }
    }

    pub(super) fn take(&mut self, token: &str) -> Option<PendingLaunch> {
        let at = self
            .launches
            .iter()
            .position(|launch| launch.token == token)?;
        Some(self.launches.remove(at))
    }

    pub(super) fn card_shown(&mut self, token: &str) {
        if let Some(launch) = self.launch_mut(token) {
            launch.card_shown = true;
        }
    }

    pub(super) fn slot_released(&mut self, token: &str) {
        if let Some(launch) = self.launch_mut(token) {
            launch.reserved = false;
        }
    }

    fn launch_mut(&mut self, token: &str) -> Option<&mut PendingLaunch> {
        self.launches
            .iter_mut()
            .find(|launch| launch.token == token)
    }

    #[must_use]
    pub(super) fn process_exited(
        &mut self,
        process: &str,
        now: Instant,
        open_classes: &[String],
    ) -> Vec<Effect> {
        let Some(at) = self
            .launches
            .iter()
            .position(|launch| launch.follows(process))
        else {
            return Vec::new();
        };
        let launch = &mut self.launches[at];
        launch.forget_process(process);
        if launch.has_processes() || !launch.exits_tell_the_outcome() {
            return Vec::new();
        }
        if launch.has_window_among(open_classes) {
            return release_of(&self.launches.remove(at)).into_iter().collect();
        }
        self.launches[at].process_exited(now);
        Vec::new()
    }

    #[must_use]
    pub(super) fn advance(&mut self, now: Instant) -> Vec<Effect> {
        let mut effects = Vec::new();
        self.launches.retain_mut(|launch| {
            let before = launch.phase;
            let fate = launch.advance(now);
            if launch.reserved && launch.phase != before {
                effects.extend(launch.caption().map(|text| Effect::Caption {
                    token: launch.token.clone(),
                    text,
                }));
            }
            if fate == Fate::Remove {
                effects.extend(release_of(launch));
            }
            fate == Fate::Keep
        });
        effects
    }

    #[must_use]
    pub(super) fn next_deadline(&self) -> Option<Instant> {
        self.launches.iter().map(PendingLaunch::next_deadline).min()
    }

    #[must_use]
    pub(super) fn rows(&self) -> Vec<Value> {
        self.launches.iter().map(PendingLaunch::row).collect()
    }
}

pub(super) fn release_of(launch: &PendingLaunch) -> Option<Effect> {
    launch.reserved.then(|| Effect::Release {
        token: launch.token.clone(),
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::super::pending_launch::{
        EXIT_GRACE, GAVE_UP_HOLD, GIVE_UP_AFTER, STARTING_TEXT_AFTER, sample,
    };
    use super::*;

    fn board_with(tokens_and_classes: &[(&str, &str)]) -> (Board, Instant) {
        let start = Instant::now();
        let mut board = Board::default();
        for (token, class) in tokens_and_classes {
            let (started, identity) = sample(token, false, &[class]);
            board.add(PendingLaunch::new(started, identity, &[], start));
        }
        (board, start)
    }

    fn tokens(board: &Board) -> Vec<String> {
        board
            .rows()
            .iter()
            .map(|row| row["id"].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn an_idle_board_has_no_rows_and_no_deadline() {
        let board = Board::default();
        assert!(board.rows().is_empty());
        assert_eq!(board.next_deadline(), None);
    }

    #[test]
    fn the_deadline_is_the_soonest_of_all_launches() {
        let (mut board, start) = board_with(&[("a", "one")]);
        let later = start + Duration::from_secs(1);
        let (started, identity) = sample("b", false, &["two"]);
        board.add(PendingLaunch::new(started, identity, &[], later));
        assert_eq!(board.next_deadline(), Some(start + STARTING_TEXT_AFTER));
        drop(board.advance(start + STARTING_TEXT_AFTER));
        assert_eq!(board.next_deadline(), Some(later + STARTING_TEXT_AFTER));
    }

    #[test]
    fn a_matching_window_ends_only_its_own_launch() {
        let (mut board, _) = board_with(&[("a", "one"), ("b", "two")]);
        drop(board.window_opened("One"));
        assert_eq!(tokens(&board), ["b"]);
        drop(board.window_opened("unrelated"));
        assert_eq!(tokens(&board), ["b"]);
    }

    #[test]
    fn a_claim_ends_the_launch_with_that_token() {
        let (mut board, _) = board_with(&[("a", "one"), ("b", "two")]);
        board.claimed("b");
        assert_eq!(tokens(&board), ["a"]);
        board.claimed("nobody");
        assert_eq!(tokens(&board), ["a"]);
    }

    #[test]
    fn taking_a_launch_hands_back_only_the_one_with_that_token() {
        let (mut board, _) = board_with(&[("a", "one"), ("b", "two")]);
        let cancelled = board.take("a").unwrap();
        assert_eq!(cancelled.token, "a");
        assert_eq!(
            cancelled.unit.as_deref(),
            Some("app-Hyprland-sample-a.scope")
        );
        assert_eq!(tokens(&board), ["b"]);
        assert!(board.take("a").is_none());
    }

    #[test]
    fn a_window_ends_only_the_oldest_launch_it_matches() {
        let (mut board, _) = board_with(&[("a", "one"), ("b", "one")]);
        drop(board.window_opened("one"));
        assert_eq!(tokens(&board), ["b"]);
        drop(board.window_opened("one"));
        assert!(board.rows().is_empty());
    }

    #[test]
    fn a_shown_card_is_remembered_only_for_its_own_launch() {
        let (mut board, _) = board_with(&[("a", "one"), ("b", "two")]);
        board.card_shown("b");
        board.card_shown("nobody");
        let shown: Vec<bool> = board
            .launches
            .iter()
            .map(|launch| launch.card_shown)
            .collect();
        assert_eq!(shown, [false, true]);
    }

    #[test]
    fn the_exit_of_a_launch_for_an_open_app_neither_ends_it_nor_starts_the_grace() {
        let start = Instant::now();
        let mut board = Board::default();
        let (started, identity) = sample("a", false, &["one"]);
        let open = ["one".to_string()];
        board.add(PendingLaunch::new(started, identity, &open, start));
        drop(board.process_exited("a", start, &open));
        assert_eq!(tokens(&board), ["a"]);
        assert_eq!(board.next_deadline(), Some(start + STARTING_TEXT_AFTER));
        drop(board.advance(start + EXIT_GRACE));
        assert_eq!(board.rows()[0]["phase"], "waiting");
    }

    #[test]
    fn an_exit_with_a_window_already_open_ends_at_once() {
        let (mut board, start) = board_with(&[("a", "one")]);
        drop(board.process_exited("a", start, &["one".to_string()]));
        assert!(board.rows().is_empty());
    }

    #[test]
    fn an_exit_without_a_window_gives_up_after_the_grace_and_goes_after_the_hold() {
        let (mut board, start) = board_with(&[("a", "one")]);
        drop(board.process_exited("a", start, &["other".to_string()]));
        assert_eq!(board.rows()[0]["phase"], "waiting");
        drop(board.advance(start + EXIT_GRACE));
        assert_eq!(board.rows()[0]["phase"], "gave_up");
        drop(board.advance(start + EXIT_GRACE + GAVE_UP_HOLD));
        assert!(board.rows().is_empty());
    }

    #[test]
    fn a_window_within_the_grace_ends_the_launch_before_it_gives_up() {
        let (mut board, start) = board_with(&[("a", "one")]);
        drop(board.process_exited("a", start, &[]));
        drop(board.window_opened("one"));
        assert!(board.rows().is_empty());
    }

    #[test]
    fn a_launch_without_a_process_ends_by_a_window_or_gives_up_at_twelve_seconds() {
        let start = Instant::now();
        let mut board = Board::default();
        for token in ["a", "b"] {
            let (mut started, identity) = sample(token, false, &["one"]);
            started.pid = None;
            started.unit = None;
            board.add(PendingLaunch::new(started, identity, &[], start));
        }
        drop(board.process_exited("a", start, &[]));
        assert_eq!(board.next_deadline(), Some(start + STARTING_TEXT_AFTER));
        drop(board.window_opened("one"));
        assert_eq!(tokens(&board), ["b"]);
        drop(board.advance(start + GIVE_UP_AFTER - Duration::from_millis(1)));
        assert_eq!(board.rows()[0]["phase"], "starting");
        drop(board.advance(start + GIVE_UP_AFTER));
        assert_eq!(board.rows()[0]["phase"], "gave_up");
    }

    #[test]
    fn a_launch_that_never_shows_a_window_gives_up_at_twelve_seconds() {
        let (mut board, start) = board_with(&[("a", "one")]);
        drop(board.advance(start + STARTING_TEXT_AFTER));
        assert_eq!(board.rows()[0]["phase"], "starting");
        drop(board.advance(start + GIVE_UP_AFTER));
        assert_eq!(board.rows()[0]["phase"], "gave_up");
        drop(board.advance(start + GIVE_UP_AFTER + GAVE_UP_HOLD));
        assert!(board.rows().is_empty());
        assert_eq!(board.next_deadline(), None);
    }
}
