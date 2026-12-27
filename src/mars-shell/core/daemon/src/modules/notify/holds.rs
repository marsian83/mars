use std::collections::BTreeSet;

use jiff::Zoned;
use serde_json::Value;

use super::night::Night;

const OUR_RECORDING: &str = "record";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Hold {
    DoNotDisturb,
    Sharing,
    Recording,
    Mirroring,
    Game,
    Night,
}

impl Hold {
    #[must_use]
    pub(super) fn name(self) -> &'static str {
        match self {
            Hold::DoNotDisturb => "dnd",
            Hold::Sharing => "sharing",
            Hold::Recording => "recording",
            Hold::Mirroring => "mirroring",
            Hold::Game => "game",
            Hold::Night => "night",
        }
    }

    #[must_use]
    pub(super) fn during(self) -> &'static str {
        match self {
            Hold::DoNotDisturb => "during Do Not Disturb",
            Hold::Sharing => "while you shared your screen",
            Hold::Recording => "while you recorded your screen",
            Hold::Mirroring => "while you mirrored your screen",
            Hold::Game => "while you played",
            Hold::Night => "overnight",
        }
    }

    #[must_use]
    pub(super) fn others_see_the_screen(self) -> bool {
        matches!(self, Hold::Sharing | Hold::Recording | Hold::Mirroring)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Screens {
    sharing_apps: BTreeSet<String>,
    recording: bool,
    mirroring: bool,
    unknown: bool,
}

impl Screens {
    #[must_use]
    pub(super) fn known(self, known: bool) -> Screens {
        Screens {
            unknown: !known,
            ..self
        }
    }

    #[must_use]
    pub(super) fn from_topics(
        capture: Option<&Value>,
        record: Option<&Value>,
        arrangement: Option<&Value>,
    ) -> Screens {
        let apps = capture.and_then(|capture| capture["apps"].as_array());
        Screens {
            sharing_apps: apps
                .into_iter()
                .flatten()
                .filter(|app| app["live"] == true || app["picture"] != true)
                .filter_map(|app| app["key"].as_str().map(String::from))
                .collect(),
            recording: record.is_some_and(|record| record["on"] == true),
            mirroring: arrangement.is_some_and(|arrangement| {
                arrangement["mirroring"] == true
                    && arrangement["choices"]["quiet_while_mirroring"] == true
            }),
            unknown: false,
        }
    }

    fn shared(&self) -> BTreeSet<String> {
        let ours = self.recording.then(|| OUR_RECORDING.to_string());
        self.sharing_apps.iter().cloned().chain(ours).collect()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Game {
    holds: bool,
    open: Option<String>,
}

impl Game {
    #[must_use]
    pub(super) fn from_topic(gamemode: Option<&Value>) -> Game {
        let Some(gamemode) = gamemode else {
            return Game::default();
        };
        let steam_game = gamemode["playing"]["id"].as_str();
        Game {
            holds: gamemode["holds_notifications"] == true,
            open: steam_game
                .or_else(|| gamemode["game"].as_str())
                .map(String::from),
        }
    }
}

#[derive(Clone, Debug, Default)]
struct TurnedOffForNow {
    shared: BTreeSet<String>,
    mirroring: bool,
    game: Option<String>,
}

pub(super) struct Holds {
    pub(super) dnd: bool,
    pub(super) while_sharing: bool,
    pub(super) night: Night,
    night_ends: Option<u64>,
    night_off_until: Option<u64>,
    screens: Screens,
    game: Game,
    off: TurnedOffForNow,
}

impl Holds {
    #[must_use]
    pub(super) fn new(
        dnd: bool,
        while_sharing: bool,
        night: Night,
        night_off_until: Option<u64>,
    ) -> Holds {
        Holds {
            dnd,
            while_sharing,
            night,
            night_ends: None,
            night_off_until,
            screens: Screens::default(),
            game: Game::default(),
            off: TurnedOffForNow::default(),
        }
    }

    pub(super) fn follow(&mut self, screens: Screens, game: Game) {
        let shared = screens.shared();
        self.off.shared.retain(|app| shared.contains(app));
        self.off.mirroring &= screens.mirroring;
        if game.open != self.off.game {
            self.off.game = None;
        }
        self.screens = screens;
        self.game = game;
    }

    pub(super) fn tell_time(&mut self, now: &Zoned) -> bool {
        let second = |at: jiff::Timestamp| u64::try_from(at.as_second()).unwrap_or_default();
        let now_s = second(now.timestamp());
        let before = self.night_off_until;
        self.night_ends = self.night.ends(now).map(second);
        self.night_off_until = before.filter(|until| *until > now_s).and(self.night_ends);
        self.night_off_until != before
    }

    #[must_use]
    pub(super) fn others_see_the_screen(&self) -> bool {
        self.screens.unknown || self.active().into_iter().any(Hold::others_see_the_screen)
    }

    #[must_use]
    pub(super) fn only_one_app_shares(&self) -> bool {
        !self.screens.unknown
            && !self.screens.recording
            && !self.screens.mirroring
            && self.screens.sharing_apps.len() == 1
    }

    #[must_use]
    pub(super) fn active(&self) -> Vec<Hold> {
        let night_holds = self.night_ends.is_some() && self.night_off_until.is_none();
        let game_holds =
            self.game.holds && (self.off.game.is_none() || self.off.game != self.game.open);
        let shares = self
            .screens
            .sharing_apps
            .iter()
            .any(|app| !self.off.shared.contains(app));
        let records = self.screens.recording && !self.off.shared.contains(OUR_RECORDING);
        [
            (Hold::DoNotDisturb, self.dnd),
            (Hold::Sharing, self.while_sharing && shares),
            (Hold::Recording, self.while_sharing && records),
            (
                Hold::Mirroring,
                self.screens.mirroring && !self.off.mirroring,
            ),
            (Hold::Game, game_holds),
            (Hold::Night, night_holds),
        ]
        .into_iter()
        .filter_map(|(hold, active)| active.then_some(hold))
        .collect()
    }

    #[must_use]
    pub(super) fn night_ends(&self) -> Option<u64> {
        self.night_ends
    }

    #[must_use]
    pub(super) fn night_off_until(&self) -> Option<u64> {
        self.night_off_until
    }

    pub(super) fn turn_off_for_now(&mut self) {
        self.off.shared = self.screens.shared();
        self.off.mirroring = self.screens.mirroring;
        if self.game.holds {
            self.off.game.clone_from(&self.game.open);
        }
        self.end_this_night();
    }

    pub(super) fn take_nights_back(&mut self) {
        self.night_off_until = None;
    }

    pub(super) fn end_this_night(&mut self) {
        if self.night_ends.is_some() {
            self.night_off_until = self.night_ends;
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::modules::theme::settings_file::NotificationsSetting;

    fn holds() -> Holds {
        let night = Night::saved(&NotificationsSetting {
            night: true,
            ..NotificationsSetting::default()
        });
        Holds::new(false, true, night, None)
    }

    fn at(text: &str) -> Zoned {
        format!("{text}[Asia/Kolkata]").parse().expect("a time")
    }

    fn sharing(apps: &[&str]) -> Screens {
        let apps: Vec<Value> = apps
            .iter()
            .map(|key| json!({"key": key, "live": true, "picture": false}))
            .collect();
        Screens::from_topics(Some(&json!({"apps": apps})), None, None)
    }

    fn game(focused: bool, open: Option<&str>) -> Game {
        let playing = open.map(|id| json!({"id": id}));
        Game::from_topic(Some(
            &json!({"holds_notifications": focused, "playing": playing}),
        ))
    }

    #[test]
    fn two_holds_at_once_last_until_the_later_one_ends() {
        let mut holds = holds();
        holds.follow(sharing(&["meet"]), game(true, Some("70")));
        assert_eq!(holds.active(), [Hold::Sharing, Hold::Game]);
        holds.follow(sharing(&[]), game(true, Some("70")));
        assert_eq!(holds.active(), [Hold::Game]);
        holds.follow(sharing(&[]), game(false, Some("70")));
        assert_eq!(holds.active(), []);
    }

    #[test]
    fn a_share_just_over_still_holds_and_a_single_picture_does_not() {
        let mut holds = holds();
        let row = |live: bool, picture: bool| {
            let capture = json!({"apps": [{"key": "a", "live": live, "picture": picture}]});
            Screens::from_topics(Some(&capture), None, None)
        };
        holds.follow(row(false, false), Game::default());
        assert_eq!(holds.active(), [Hold::Sharing]);
        holds.follow(row(false, true), Game::default());
        assert_eq!(holds.active(), []);
    }

    #[test]
    fn our_own_recording_and_a_mirrored_screen_hold_too() {
        let mut holds = holds();
        let mirrored = json!({"mirroring": true, "choices": {"quiet_while_mirroring": true}});
        let screens = Screens::from_topics(None, Some(&json!({"on": true})), Some(&mirrored));
        holds.follow(screens.clone(), Game::default());
        assert_eq!(holds.active(), [Hold::Recording, Hold::Mirroring]);
        holds.while_sharing = false;
        holds.follow(screens, Game::default());
        assert_eq!(holds.active(), [Hold::Mirroring]);
    }

    #[test]
    fn turned_off_for_now_ends_with_the_share_it_was_for_and_not_with_another() {
        let mut holds = holds();
        holds.follow(sharing(&["meet"]), Game::default());
        holds.turn_off_for_now();
        assert_eq!(holds.active(), []);
        holds.follow(sharing(&["meet", "obs"]), Game::default());
        assert_eq!(holds.active(), [Hold::Sharing], "a second share is quiet");
        holds.follow(sharing(&["meet"]), Game::default());
        assert_eq!(holds.active(), []);
        holds.follow(sharing(&[]), Game::default());
        holds.follow(sharing(&["meet"]), Game::default());
        assert_eq!(holds.active(), [Hold::Sharing], "the next meeting is quiet");
    }

    #[test]
    fn turned_off_for_now_in_a_game_lasts_while_it_is_open() {
        let mut holds = holds();
        holds.follow(Screens::default(), game(true, Some("70")));
        holds.turn_off_for_now();
        for focused in [false, true, false, true] {
            holds.follow(Screens::default(), game(focused, Some("70")));
            assert_eq!(holds.active(), []);
        }
        holds.follow(Screens::default(), game(false, None));
        holds.follow(Screens::default(), game(true, Some("70")));
        assert_eq!(holds.active(), [Hold::Game]);
    }

    #[test]
    fn a_night_turned_off_comes_back_the_next_evening() {
        let mut holds = holds();
        holds.tell_time(&at("2027-03-03T23:00:00"));
        assert_eq!(holds.active(), [Hold::Night]);
        holds.turn_off_for_now();
        holds.tell_time(&at("2027-03-04T03:00:00"));
        assert_eq!(holds.active(), []);
        holds.tell_time(&at("2027-03-04T22:00:00"));
        assert_eq!(holds.active(), [Hold::Night]);
    }

    #[test]
    fn switched_on_again_by_hand_the_same_night_holds() {
        let mut holds = holds();
        holds.tell_time(&at("2027-03-03T23:00:00"));
        holds.turn_off_for_now();
        assert_eq!(holds.active(), []);
        holds.take_nights_back();
        holds.tell_time(&at("2027-03-03T23:01:00"));
        assert_eq!(holds.active(), [Hold::Night]);
    }

    #[test]
    fn a_night_turned_off_stays_off_when_its_end_moves() {
        let mut holds = holds();
        holds.tell_time(&at("2027-03-03T23:00:00"));
        holds.end_this_night();
        holds.night = Night::saved(&NotificationsSetting {
            night: true,
            night_to: Some("10:00".into()),
            ..NotificationsSetting::default()
        });
        assert!(holds.tell_time(&at("2027-03-03T23:01:00")), "to be saved");
        holds.tell_time(&at("2027-03-04T09:00:00"));
        assert_eq!(holds.active(), []);
        holds.tell_time(&at("2027-03-04T22:00:00"));
        assert_eq!(holds.active(), [Hold::Night]);
    }

    #[test]
    fn until_the_screens_are_known_others_may_see_them() {
        let mut holds = holds();
        holds.follow(Screens::default().known(false), Game::default());
        assert!(!holds.only_one_app_shares());
        assert!(holds.others_see_the_screen());
        assert_eq!(holds.active(), []);
        holds.follow(Screens::default().known(true), Game::default());
        assert!(!holds.others_see_the_screen());
    }

    #[test]
    fn a_night_turned_off_is_still_off_after_a_restart() {
        let mut before = holds();
        before.tell_time(&at("2027-03-03T23:00:00"));
        before.end_this_night();
        let mut after = Holds::new(false, true, before.night, before.night_off_until());
        after.tell_time(&at("2027-03-03T23:05:00"));
        assert_eq!(after.active(), []);
    }

    #[test]
    fn do_not_disturb_within_a_night_leaves_the_night_until_turned_off_by_hand() {
        let mut holds = holds();
        holds.tell_time(&at("2027-03-03T23:00:00"));
        holds.dnd = true;
        assert_eq!(holds.active(), [Hold::DoNotDisturb, Hold::Night]);
        holds.dnd = false;
        assert_eq!(holds.active(), [Hold::Night]);
        holds.end_this_night();
        assert_eq!(holds.active(), []);
    }
}
