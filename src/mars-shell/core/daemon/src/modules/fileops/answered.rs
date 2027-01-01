use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::clash_list::{Clash, Reason, Side};
use super::job::ClashAnswer;
use crate::util::wire_path;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct AnsweredScan {
    #[serde(with = "wire_path::one")]
    pub about: PathBuf,
    clashes: Vec<AnsweredClash>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct AnsweredClash {
    #[serde(with = "wire_path::one")]
    path: PathBuf,
    size: u64,
    modified: i64,
    answer: ClashAnswer,
}

impl AnsweredClash {
    fn is_still(&self, item: &Side) -> bool {
        self.size == item.size && self.modified == item.modified
    }
}

impl AnsweredScan {
    #[must_use]
    pub(super) fn new(about: &Path, clashes: &[&Clash], ticks: &[ClashAnswer]) -> AnsweredScan {
        AnsweredScan {
            about: about.to_path_buf(),
            clashes: clashes
                .iter()
                .zip(ticks)
                .map(|(clash, answer)| {
                    let item = clash.asked_about();
                    AnsweredClash {
                        path: item.path.clone(),
                        size: item.size,
                        modified: item.modified,
                        answer: *answer,
                    }
                })
                .collect(),
        }
    }

    #[must_use]
    pub(super) fn ticks_again(&self, clashes: &[Clash]) -> Vec<Option<ClashAnswer>> {
        let by_path: HashMap<&Path, &AnsweredClash> = self
            .clashes
            .iter()
            .map(|known| (known.path.as_path(), known))
            .collect();
        clashes
            .iter()
            .map(|clash| {
                let item = clash.asked_about();
                match by_path.get(item.path.as_path()) {
                    Some(known) if known.is_still(item) => Some(known.answer),
                    _ => took_the_name(clash).then_some(ClashAnswer::Skip),
                }
            })
            .collect()
    }
}

fn took_the_name(clash: &Clash) -> bool {
    match &clash.reason {
        Reason::Exists(target) => {
            target.kind == clash.source.kind && target.size == clash.source.size
        }
        Reason::BadName(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn side(path: &str, size: u64, modified: i64) -> Side {
        Side {
            path: PathBuf::from(path),
            kind: "file",
            size,
            modified,
        }
    }

    fn clash(source: Side, target: Side) -> Clash {
        Clash {
            name: "a".to_string(),
            source,
            reason: Reason::Exists(target),
        }
    }

    #[test]
    fn an_answer_counts_again_only_for_the_item_it_was_given_about() {
        let listed = clash(side("/from/a", 3, 90), side("/into/a", 7, 50));
        let scan = AnsweredScan::new(Path::new("/into"), &[&listed], &[ClashAnswer::Replace]);
        let ticked = |target: Side| {
            scan.ticks_again(&[clash(side("/from/a", 3, 90), target)])
                .remove(0)
        };

        assert_eq!(ticked(side("/into/a", 7, 50)), Some(ClashAnswer::Replace));
        assert_eq!(ticked(side("/into/a", 3, 90)), Some(ClashAnswer::Skip));
        assert_eq!(ticked(side("/into/a", 8, 99)), None);
        assert_eq!(ticked(side("/into/b", 8, 99)), None);
    }

    #[test]
    fn an_answered_scan_reads_back_as_it_was_written() {
        let scan = AnsweredScan::new(
            Path::new("/into"),
            &[&clash(side("/from/a", 3, 90), side("/into/a", 7, 50))],
            &[ClashAnswer::KeepBoth],
        );
        let written = serde_json::to_value(&scan).unwrap();

        assert_eq!(
            written,
            serde_json::json!({"about": "/into", "clashes": [
                {"path": "/into/a", "size": 7, "modified": 50, "answer": "keep_both"}
            ]})
        );
        assert_eq!(
            serde_json::from_value::<AnsweredScan>(written).unwrap(),
            scan
        );
    }
}
