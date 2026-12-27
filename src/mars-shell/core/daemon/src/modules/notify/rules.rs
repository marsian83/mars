use serde_json::{Map, Value, json};

use super::choices::{Choices, Level};
use super::holds::{Hold, Holds};
use super::origin::Origin;

const CALLS_IN_THE_INBOX: &str = "inbox/";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Manner {
    pub(super) without_its_words: bool,
    pub(super) sounds: bool,
    pub(super) stays: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Passage {
    Dropped,
    OnlyListed,
    Held(Hold),
    Shown(Manner),
}

pub(super) struct Rules {
    pub(super) holds: Holds,
    pub(super) choices: Choices,
}

impl Rules {
    #[must_use]
    pub(super) fn passage(&self, origin: &Origin) -> Passage {
        match origin {
            Origin::App(sender) => self.passage_of_app(&sender.key),
            Origin::Mars {
                shows_in_quiet,
                said_to_others,
            } => match self.holds.active().first() {
                Some(hold) if !shows_in_quiet => Passage::Held(*hold),
                _ => Passage::Shown(Manner {
                    without_its_words: said_to_others.is_some()
                        && self.holds.others_see_the_screen(),
                    sounds: true,
                    stays: false,
                }),
            },
        }
    }

    fn passage_of_app(&self, key: &str) -> Passage {
        let choice = self.choices.of(key);
        match (choice.level, self.holds.active().first()) {
            (Level::Off, _) => Passage::Dropped,
            (Level::Quiet, _) => Passage::OnlyListed,
            (Level::Show, Some(hold)) if !choice.in_quiet => Passage::Held(*hold),
            (Level::Show, _) => Passage::Shown(Manner {
                without_its_words: self.holds.others_see_the_screen(),
                sounds: choice.sound,
                stays: choice.stays,
            }),
        }
    }

    #[must_use]
    pub(super) fn calls(&self) -> Value {
        let chosen: Map<String, Value> = self
            .choices
            .keys()
            .filter(|key| key.starts_with(CALLS_IN_THE_INBOX))
            .map(|key| (key.clone(), self.call_from(key)))
            .collect();
        json!({
            "apps": chosen,
            "others": self.call_from(""),
            "only_one_app_shares": self.holds.only_one_app_shares(),
        })
    }

    fn call_from(&self, key: &str) -> Value {
        let manner = match self.passage_of_app(key) {
            Passage::Shown(manner) => Some(manner),
            Passage::Dropped | Passage::OnlyListed | Passage::Held(_) => None,
        };
        json!({
            "shows": manner.is_some(),
            "rings": manner.is_some_and(|manner| manner.sounds),
            "without_its_words": self.holds.others_see_the_screen(),
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::holds::{Game, Screens};
    use super::super::night::Night;
    use super::super::origin::Said;
    use super::*;
    use crate::modules::theme::settings_file::NotificationsSetting;

    const NOW: u64 = 1_800_000_000;
    const PLAIN: Manner = Manner {
        without_its_words: false,
        sounds: true,
        stays: false,
    };

    fn rules() -> Rules {
        let night = Night::saved(&NotificationsSetting {
            night: true,
            ..NotificationsSetting::default()
        });
        Rules {
            holds: Holds::new(false, true, night, None),
            choices: Choices::default(),
        }
    }

    fn app(key: &str) -> Origin {
        Origin::App(super::super::origin::Sender {
            key: key.into(),
            name: key.into(),
            icon: String::new(),
        })
    }

    fn sharing() -> Screens {
        let capture = json!({"apps": [{"key": "meet", "live": true}]});
        Screens::from_topics(Some(&capture), None, None)
    }

    fn mirroring() -> Screens {
        let choices = json!({"quiet_while_mirroring": true});
        Screens::from_topics(
            None,
            None,
            Some(&json!({"mirroring": true, "choices": choices})),
        )
    }

    fn playing() -> Game {
        Game::from_topic(Some(&json!({"holds_notifications": true, "game": "g"})))
    }

    fn in_each_hold() -> Vec<(Hold, Rules)> {
        [
            Hold::DoNotDisturb,
            Hold::Sharing,
            Hold::Recording,
            Hold::Mirroring,
            Hold::Game,
            Hold::Night,
        ]
        .into_iter()
        .map(|hold| {
            let mut rules = rules();
            let recording = Screens::from_topics(None, Some(&json!({"on": true})), None);
            match hold {
                Hold::DoNotDisturb => rules.holds.dnd = true,
                Hold::Sharing => rules.holds.follow(sharing(), Game::default()),
                Hold::Recording => rules.holds.follow(recording, Game::default()),
                Hold::Mirroring => rules.holds.follow(mirroring(), Game::default()),
                Hold::Game => rules.holds.follow(Screens::default(), playing()),
                Hold::Night => {
                    let evening = "2027-03-03T23:00:00[Asia/Kolkata]";
                    rules.holds.tell_time(&evening.parse().expect("a time"));
                }
            }
            (hold, rules)
        })
        .collect()
    }

    fn choose(rules: &mut Rules, key: &str, choice: &Value) {
        rules.choices.change(key, choice, NOW).expect("a choice");
    }

    #[test]
    fn with_nothing_quiet_everyone_shows() {
        assert_eq!(rules().passage(&app("chat")), Passage::Shown(PLAIN));
    }

    #[test]
    fn a_call_in_each_quiet_time_shows_and_rings_only_when_its_app_may() {
        for (hold, mut rules) in in_each_hold() {
            assert_eq!(rules.passage(&app("inbox/chat")), Passage::Held(hold));
            assert_eq!(rules.calls()["others"]["shows"], false, "{hold:?}");
            assert_eq!(rules.calls()["others"]["rings"], false, "{hold:?}");
            choose(&mut rules, "inbox/chat", &json!({"in_quiet": true}));
            let Passage::Shown(manner) = rules.passage(&app("inbox/chat")) else {
                panic!("{hold:?}: a call let through shows");
            };
            assert_eq!(manner.without_its_words, hold.others_see_the_screen());
            let call = &rules.calls()["apps"]["inbox/chat"];
            assert_eq!(call["shows"], true, "{hold:?}");
            assert_eq!(call["rings"], true, "{hold:?}");
            assert_eq!(call["without_its_words"], manner.without_its_words);
            assert_eq!(rules.calls()["others"]["shows"], false, "{hold:?}");
        }
    }

    #[test]
    fn a_quiet_or_off_app_never_rings() {
        for level in ["quiet", "off"] {
            let mut rules = rules();
            choose(
                &mut rules,
                "inbox/chat",
                &json!({"level": level, "in_quiet": true}),
            );
            assert_eq!(rules.calls()["apps"]["inbox/chat"]["rings"], false);
            assert_eq!(rules.calls()["apps"]["inbox/chat"]["shows"], false);
        }
    }

    #[test]
    fn an_app_without_a_sound_shows_its_call_and_does_not_ring() {
        let mut rules = rules();
        choose(&mut rules, "inbox/chat", &json!({"sound": false}));
        assert_eq!(rules.calls()["apps"]["inbox/chat"]["shows"], true);
        assert_eq!(rules.calls()["apps"]["inbox/chat"]["rings"], false);
    }

    #[test]
    fn our_warnings_show_in_full_in_every_quiet_time_and_our_other_news_waits() {
        for (hold, rules) in in_each_hold() {
            let own = |shows_in_quiet| rules.passage(&Origin::mars(shows_in_quiet));
            assert_eq!(own(true), Passage::Shown(PLAIN), "{hold:?}");
            assert_eq!(own(false), Passage::Held(hold));
        }
    }

    #[test]
    fn what_the_user_typed_is_never_on_a_screen_others_see() {
        let reminder = Origin::Mars {
            shows_in_quiet: true,
            said_to_others: Some(Said {
                summary: "Reminder".into(),
                body: "14:00".into(),
            }),
        };
        for (hold, rules) in in_each_hold() {
            let shown = Manner {
                without_its_words: hold.others_see_the_screen(),
                ..PLAIN
            };
            assert_eq!(rules.passage(&reminder), Passage::Shown(shown), "{hold:?}");
        }
    }

    #[test]
    fn quiet_and_off_hold_with_nothing_else_quiet() {
        let mut rules = rules();
        choose(&mut rules, "chat", &json!({"level": "quiet"}));
        choose(&mut rules, "shop", &json!({"level": "off"}));
        assert_eq!(rules.passage(&app("chat")), Passage::OnlyListed);
        assert_eq!(rules.passage(&app("shop")), Passage::Dropped);
    }
}
