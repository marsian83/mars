use serde_json::{Value, json};

use super::item_runs::ItemRuns;
use crate::modules::theme::choice::Choice;
use crate::modules::theme::settings_file::{BAR_LOGO, BAR_WORKSPACES};

const LEFT: &str = "left";
const MIDDLE: &str = "middle";
const RIGHT: &str = "right";
const LOGO: &str = "notifications";
const WORKSPACES: &str = "workspaces";

pub(super) const WORKSPACES_PLACES: Choice = Choice {
    key: BAR_WORKSPACES,
    names: &[LEFT, MIDDLE, RIGHT],
    default: MIDDLE,
};
pub(super) const LOGO_ENDS: Choice = Choice {
    key: BAR_LOGO,
    names: &[LEFT, RIGHT],
    default: LEFT,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    Left,
    Middle,
    Right,
}

impl Place {
    #[must_use]
    pub(super) fn of_workspaces(saved: Option<&str>) -> Place {
        match WORKSPACES_PLACES.in_effect(saved) {
            LEFT => Place::Left,
            RIGHT => Place::Right,
            _ => Place::Middle,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum End {
    Left,
    Right,
}

impl End {
    #[must_use]
    pub(super) fn of_logo(saved: Option<&str>) -> End {
        if LOGO_ENDS.in_effect(saved) == RIGHT {
            End::Right
        } else {
            End::Left
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Group {
    Strip,
    Items(Vec<&'static str>),
}

impl Group {
    #[must_use]
    fn of_run(ids: Vec<&'static str>) -> Vec<Group> {
        if ids.is_empty() {
            Vec::new()
        } else {
            vec![Group::Items(ids)]
        }
    }

    #[must_use]
    fn ids(&self) -> &[&'static str] {
        match self {
            Group::Strip => &[WORKSPACES],
            Group::Items(ids) => ids,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Places {
    left: Vec<Group>,
    middle: Vec<Group>,
    right: Vec<Group>,
}

impl Places {
    #[must_use]
    pub(super) fn derived(items: &ItemRuns, workspaces: Place, logo: End) -> Places {
        let strip = || vec![Group::Strip];
        let places = match workspaces {
            Place::Left => Places {
                left: strip(),
                middle: Vec::new(),
                right: Group::of_run(items.together()),
            },
            Place::Middle => Places {
                left: Group::of_run(items.start().to_vec()),
                middle: strip(),
                right: Group::of_run(items.end().to_vec()),
            },
            Place::Right => Places {
                left: Group::of_run(items.together()),
                middle: Vec::new(),
                right: strip(),
            },
        };
        places.with_logo_at(logo)
    }

    #[must_use]
    fn with_logo_at(mut self, end: End) -> Places {
        match end {
            End::Left => match self.left.first_mut() {
                Some(Group::Items(ids)) => ids.insert(0, LOGO),
                _ => self.left.insert(0, Group::Items(vec![LOGO])),
            },
            End::Right => match self.right.last_mut() {
                Some(Group::Items(ids)) => ids.push(LOGO),
                _ => self.right.push(Group::Items(vec![LOGO])),
            },
        }
        self
    }

    #[must_use]
    pub(super) fn shown(&self) -> Value {
        json!({
            "left": ids_of(&self.left),
            "middle": ids_of(&self.middle),
            "right": ids_of(&self.right),
        })
    }
}

#[must_use]
pub(super) fn moved(items: &ItemRuns, workspaces: Place, logo: End) -> bool {
    workspaces != Place::of_workspaces(None)
        || logo != End::of_logo(None)
        || *items != ItemRuns::default()
}

#[must_use]
fn ids_of(groups: &[Group]) -> Vec<&[&'static str]> {
    groups.iter().map(Group::ids).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACES: [Place; 3] = [Place::Left, Place::Middle, Place::Right];
    const ENDS: [End; 2] = [End::Left, End::Right];

    fn items(runs: &[&[&'static str]]) -> Group {
        Group::Items(runs.concat())
    }

    fn saved(ids: &[&str]) -> Vec<String> {
        ids.iter().map(ToString::to_string).collect()
    }

    fn assert_layouts(workspaces: Place, left: Places, right: Places) {
        let runs = ItemRuns::default();
        for (logo_end, wanted) in [(End::Left, left), (End::Right, right)] {
            assert_eq!(
                Places::derived(&runs, workspaces, logo_end),
                wanted,
                "{workspaces:?} {logo_end:?}"
            );
        }
    }

    #[test]
    fn workspaces_in_the_middle_split_the_items_around_them() {
        let runs = ItemRuns::default();
        let (start, end, logo) = (runs.start(), runs.end(), [LOGO]);
        assert_layouts(
            Place::Middle,
            Places {
                left: vec![items(&[&logo, start])],
                middle: vec![Group::Strip],
                right: vec![items(&[end])],
            },
            Places {
                left: vec![items(&[start])],
                middle: vec![Group::Strip],
                right: vec![items(&[end, &logo])],
            },
        );
    }

    #[test]
    fn workspaces_on_the_left_send_the_items_right() {
        let runs = ItemRuns::default();
        let (start, end, logo) = (runs.start(), runs.end(), [LOGO]);
        assert_layouts(
            Place::Left,
            Places {
                left: vec![items(&[&logo]), Group::Strip],
                middle: vec![],
                right: vec![items(&[start, end])],
            },
            Places {
                left: vec![Group::Strip],
                middle: vec![],
                right: vec![items(&[start, end, &logo])],
            },
        );
    }

    #[test]
    fn workspaces_on_the_right_send_the_items_left() {
        let runs = ItemRuns::default();
        let (start, end, logo) = (runs.start(), runs.end(), [LOGO]);
        assert_layouts(
            Place::Right,
            Places {
                left: vec![items(&[&logo, start, end])],
                middle: vec![],
                right: vec![Group::Strip],
            },
            Places {
                left: vec![items(&[start, end])],
                middle: vec![],
                right: vec![Group::Strip, items(&[&logo])],
            },
        );
    }

    #[test]
    fn every_layout_shows_each_id_once_in_groups_that_hold_something_with_the_logo_at_its_end() {
        let every = saved(&ItemRuns::default().together());
        let some_runs = [
            ItemRuns::default(),
            ItemRuns::in_effect(&[], &every),
            ItemRuns::in_effect(&every, &[]),
            ItemRuns::in_effect(&saved(&["power", "media"]), &saved(&["claude", "wifi"])),
        ];
        for runs in &some_runs {
            let mut every_id = [&[LOGO, WORKSPACES][..], runs.start(), runs.end()].concat();
            every_id.sort_unstable();
            for workspaces in PLACES {
                for logo in ENDS {
                    let places = Places::derived(runs, workspaces, logo);
                    let groups: Vec<&[&str]> = places
                        .left
                        .iter()
                        .chain(&places.middle)
                        .chain(&places.right)
                        .map(Group::ids)
                        .collect();
                    let mut ids = groups.concat();
                    ids.sort_unstable();
                    assert_eq!(ids, every_id, "{workspaces:?} {logo:?}");
                    assert!(
                        groups.iter().all(|group| !group.is_empty()),
                        "{workspaces:?} {logo:?}"
                    );
                    let far_left = places.left.first().and_then(|group| group.ids().first());
                    let far_right = places.right.last().and_then(|group| group.ids().last());
                    let at_its_end = match logo {
                        End::Left => far_left,
                        End::Right => far_right,
                    };
                    assert_eq!(at_its_end, Some(&LOGO), "{workspaces:?} {logo:?}");
                }
            }
        }
    }

    #[test]
    fn a_saved_name_the_shell_does_not_know_reads_as_the_default() {
        assert_eq!(Place::of_workspaces(None), Place::Middle);
        assert_eq!(Place::of_workspaces(Some("top")), Place::Middle);
        assert_eq!(Place::of_workspaces(Some("right")), Place::Right);
        assert_eq!(End::of_logo(None), End::Left);
        assert_eq!(End::of_logo(Some("middle")), End::Left);
        assert_eq!(End::of_logo(Some("right")), End::Right);
    }

    #[test]
    fn a_saved_order_splits_where_it_was_saved_only_while_the_workspaces_are_in_the_middle() {
        let runs = ItemRuns::in_effect(
            &saved(&["power", "media"]),
            &saved(&[
                "claude",
                "calendar",
                "privacy",
                "recording",
                "inbox",
                "fileops",
                "devices",
                "vpn",
                "wifi",
                "sound",
                "bluetooth",
                "cpu",
            ]),
        );
        let (start, end) = (runs.start(), runs.end());
        assert_eq!(start, ["power", "media"]);
        let logo: &[&str] = &[LOGO];
        let table = [
            (
                Place::Left,
                Places {
                    left: vec![items(&[logo]), Group::Strip],
                    middle: vec![],
                    right: vec![items(&[start, end])],
                },
            ),
            (
                Place::Middle,
                Places {
                    left: vec![items(&[logo, start])],
                    middle: vec![Group::Strip],
                    right: vec![items(&[end])],
                },
            ),
            (
                Place::Right,
                Places {
                    left: vec![items(&[logo, start, end])],
                    middle: vec![],
                    right: vec![Group::Strip],
                },
            ),
        ];
        for (workspaces, wanted) in table {
            assert_eq!(
                Places::derived(&runs, workspaces, End::Left),
                wanted,
                "{workspaces:?}"
            );
        }
    }

    #[test]
    fn an_empty_run_gives_no_group_with_the_workspaces_in_the_middle() {
        let every = saved(&ItemRuns::default().together());
        let runs = ItemRuns::in_effect(&[], &every);
        let places = Places::derived(&runs, Place::Middle, End::Right);
        let logo: &[&str] = &[LOGO];
        assert!(places.left.is_empty());
        assert_eq!(places.right, [items(&[runs.end(), logo])]);
    }

    #[test]
    fn only_the_default_places_are_not_moved() {
        let defaults = ItemRuns::default();
        assert!(!moved(&defaults, Place::Middle, End::Left));
        assert!(moved(&defaults, Place::Left, End::Left));
        assert!(moved(&defaults, Place::Middle, End::Right));
        let reordered = ItemRuns::in_effect(&saved(&["media"]), &[]);
        assert_ne!(reordered, defaults);
        assert!(moved(&reordered, Place::Middle, End::Left));
        let saved_as_default =
            ItemRuns::in_effect(&saved(defaults.start()), &saved(defaults.end()));
        assert!(!moved(&saved_as_default, Place::Middle, End::Left));
    }
}
