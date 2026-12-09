use serde_json::{Value, json};

use crate::mailbox::CmdError;
use crate::modules::theme::settings_file::{BAR_END, BAR_START, Entry};

pub(super) const ITEMS: &str = "items";
const START: &[&str] = &["claude", "calendar", "media"];
const END: &[&str] = &[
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
    "power",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ItemRuns {
    start: Vec<&'static str>,
    end: Vec<&'static str>,
}

impl Default for ItemRuns {
    fn default() -> ItemRuns {
        ItemRuns {
            start: START.to_vec(),
            end: END.to_vec(),
        }
    }
}

impl ItemRuns {
    #[must_use]
    pub(super) fn in_effect(start: &[String], end: &[String]) -> ItemRuns {
        let mut taken = Vec::new();
        let mut start = kept(start, &mut taken);
        let mut end = kept(end, &mut taken);
        start.extend(START.iter().copied().filter(|id| !taken.contains(id)));
        end.extend(END.iter().copied().filter(|id| !taken.contains(id)));
        ItemRuns { start, end }
    }

    pub(super) fn entries(asked: &Value) -> Result<[(&'static str, Entry); 2], CmdError> {
        let runs = ItemRuns::asked(asked).ok_or_else(|| {
            CmdError::bad_request(format!(
                "{ITEMS}: {{{BAR_START}, {BAR_END}}}, lists holding every item id once"
            ))
        })?;
        if runs == ItemRuns::default() {
            return Ok([(BAR_START, Entry::Absent), (BAR_END, Entry::Absent)]);
        }
        let texts = |run: &[&str]| Entry::Texts(run.iter().map(ToString::to_string).collect());
        Ok([(BAR_START, texts(&runs.start)), (BAR_END, texts(&runs.end))])
    }

    #[must_use]
    fn asked(asked: &Value) -> Option<ItemRuns> {
        let run = |key: &str| -> Option<Vec<&'static str>> {
            asked
                .get(key)?
                .as_array()?
                .iter()
                .map(|id| id.as_str().and_then(known))
                .collect()
        };
        let runs = ItemRuns {
            start: run(BAR_START)?,
            end: run(BAR_END)?,
        };
        let mut asked_ids = runs.together();
        let mut every_id = ItemRuns::default().together();
        asked_ids.sort_unstable();
        every_id.sort_unstable();
        (asked_ids == every_id).then_some(runs)
    }

    #[must_use]
    pub(super) fn start(&self) -> &[&'static str] {
        &self.start
    }

    #[must_use]
    pub(super) fn end(&self) -> &[&'static str] {
        &self.end
    }

    #[must_use]
    pub(super) fn together(&self) -> Vec<&'static str> {
        [self.start.as_slice(), self.end.as_slice()].concat()
    }

    #[must_use]
    pub(super) fn shown(&self) -> Value {
        json!({"start": self.start, "end": self.end})
    }
}

#[must_use]
fn known(id: &str) -> Option<&'static str> {
    START
        .iter()
        .chain(END)
        .find(|listed| **listed == id)
        .copied()
}

#[must_use]
fn kept(saved: &[String], taken: &mut Vec<&'static str>) -> Vec<&'static str> {
    let mut run = Vec::new();
    for id in saved.iter().filter_map(|id| known(id)) {
        if !taken.contains(&id) {
            taken.push(id);
            run.push(id);
        }
    }
    run
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(ids: &[&str]) -> Vec<String> {
        ids.iter().map(ToString::to_string).collect()
    }

    fn runs(start: &[&'static str], end: &[&'static str]) -> ItemRuns {
        ItemRuns {
            start: start.to_vec(),
            end: end.to_vec(),
        }
    }

    fn assert_read_as<const N: usize>(table: [(&[&str], &[&str], ItemRuns); N]) {
        for (start, end, wanted) in table {
            assert_eq!(
                ItemRuns::in_effect(&saved(start), &saved(end)),
                wanted,
                "{start:?} {end:?}"
            );
        }
    }

    #[test]
    fn a_saved_order_keeps_its_items_and_the_rest_come_in_their_default_place() {
        assert_read_as([
            (&[], &[], ItemRuns::default()),
            (
                &["media", "claude", "calendar"],
                &[],
                runs(&["media", "claude", "calendar"], END),
            ),
            (
                &["power"],
                &[],
                runs(
                    &["power", "claude", "calendar", "media"],
                    &END[..END.len() - 1],
                ),
            ),
            (
                &[],
                &["media", "power", "cpu"],
                runs(
                    &["claude", "calendar"],
                    &[
                        "media",
                        "power",
                        "cpu",
                        "privacy",
                        "recording",
                        "inbox",
                        "fileops",
                        "devices",
                        "vpn",
                        "wifi",
                        "sound",
                        "bluetooth",
                    ],
                ),
            ),
        ]);
    }

    #[test]
    fn a_saved_order_never_loses_an_item_or_shows_one_twice() {
        let every: Vec<&str> = [START, END].concat();
        assert_read_as([
            (
                &["comet", "media", "workspaces", "notifications", "claude"],
                &["calendar"],
                runs(
                    &["media", "claude"],
                    &[["calendar"].as_slice(), END].concat(),
                ),
            ),
            (
                &["media", "media", "wifi"],
                &["wifi", "media", "claude"],
                runs(
                    &["media", "wifi", "calendar"],
                    &[
                        "claude",
                        "privacy",
                        "recording",
                        "inbox",
                        "fileops",
                        "devices",
                        "vpn",
                        "sound",
                        "bluetooth",
                        "cpu",
                        "power",
                    ],
                ),
            ),
            (&[], &every, runs(&[], &every)),
        ]);
    }

    #[test]
    fn an_order_is_taken_only_when_it_holds_every_item_once() {
        let every: Vec<&str> = [START, END].concat();
        let reversed: Vec<&str> = every.iter().rev().copied().collect();
        for (start, end) in [
            (json!(START), json!(END)),
            (json!([]), json!(every)),
            (json!(reversed), json!([])),
            (json!(["power"]), json!(every[..every.len() - 1])),
        ] {
            let asked = json!({"start": start, "end": end});
            assert!(ItemRuns::entries(&asked).is_ok(), "{asked}");
        }
        let without_power = &every[..every.len() - 1];
        for wrong in [
            json!({}),
            json!({"start": START}),
            json!({"end": every}),
            json!({"start": [], "end": without_power}),
            json!({"start": ["power"], "end": every}),
            json!({"start": ["comet"], "end": every}),
            json!({"start": ["notifications"], "end": every}),
            json!({"start": ["workspaces"], "end": every}),
            json!({"start": [1], "end": every}),
            json!({"start": "claude", "end": every}),
            json!({"start": [], "end": null}),
            json!([START, END]),
        ] {
            assert_eq!(
                ItemRuns::entries(&wrong).unwrap_err().code,
                "bad_request",
                "{wrong}"
            );
        }
    }

    #[test]
    fn the_default_order_is_saved_as_no_order() {
        let defaults = ItemRuns::default();
        let asked = json!({"start": defaults.start(), "end": defaults.end()});
        assert_eq!(
            ItemRuns::entries(&asked).unwrap(),
            [(BAR_START, Entry::Absent), (BAR_END, Entry::Absent)]
        );
    }

    #[test]
    fn a_taken_order_is_saved_as_asked() {
        let asked = json!({"start": ["media"], "end": ["power", "claude", "calendar", "privacy", "recording",
            "inbox", "fileops", "devices", "vpn", "wifi", "sound", "bluetooth", "cpu"]});
        assert_eq!(
            ItemRuns::entries(&asked).unwrap(),
            [
                (BAR_START, Entry::Texts(saved(&["media"]))),
                (
                    BAR_END,
                    Entry::Texts(saved(&[
                        "power",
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
                        "cpu"
                    ]))
                )
            ]
        );
    }

    #[test]
    fn the_topic_shows_both_runs() {
        assert_eq!(
            ItemRuns::default().shown(),
            json!({"start": START, "end": END})
        );
    }
}
