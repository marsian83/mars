pub mod archive;
mod bookmarks;
pub(crate) mod commands;
mod details;
mod filter;
pub(crate) mod folder_helpers;
mod folder_read;
mod folders;
#[cfg(test)]
mod folders_tests;
mod left_folders;
pub(crate) mod listing;
mod markdown;
mod memory;
pub mod mime;
pub(crate) mod moving;
pub(crate) mod naming;
pub(crate) mod order;
mod pages;
#[cfg(test)]
mod pages_tests;
mod photo;
mod picks;
#[cfg(test)]
mod picks_tests;
pub(crate) mod places;
mod recent;
#[cfg(test)]
mod rename_tests;
pub mod renaming;
mod search;
mod serving;
mod shown_rows;
mod sniff;
pub(crate) mod special;
mod templates;
pub(crate) mod thumbs;
pub(crate) mod trash;
#[cfg(test)]
mod trash_batch_tests;
#[cfg(test)]
mod trash_places_tests;
pub(crate) mod watching;

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use mars_core_proto::Kind;
use serde_json::Value;

use crate::hub::ClientId;
use crate::mailbox::{CmdError, Reply};
use crate::module::{BoxFuture, Ctx, Module};
use crate::util::arrivals::ArrivalBoard;
use archive::unlocked::Unlocked;
use folders::{FolderPart, PlaceFacts};
use listing::{Entry, Listing};
use picks::{PickEnd, Request};
use recent::{DeviceFinds, Found};
use renaming::ShownPlans;
use serving::Serving;

pub struct Files {
    pub arrivals: ArrivalBoard,
    pub unlocked: Unlocked,
    pub shown_plans: ShownPlans,
}

const FAMILIES: &[(&str, Kind)] = &[
    ("files.places/*", Kind::State),
    ("files.place/*", Kind::State),
    ("files.folder/*", Kind::List),
    ("files.recent/*", Kind::List),
    ("files.search/*", Kind::List),
    ("files.renaming/*", Kind::List),
    ("files.renaming_state/*", Kind::State),
    ("files.templates/*", Kind::State),
    ("files.choices/*", Kind::State),
];

impl Module for Files {
    fn id(&self) -> &'static str {
        "files"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        FAMILIES
            .iter()
            .map(|(name, kind)| ((*name).to_string(), *kind))
            .collect()
    }

    fn timeout(&self, verb: &str) -> Option<Duration> {
        (verb != "files.pick").then_some(crate::module::DEFAULT_COMMAND_TIMEOUT)
    }

    fn latest_key(&self, verb: &str, args: &Value) -> Option<String> {
        match verb {
            "files.view" => Some(format!(
                "{verb} {}",
                args["path"].as_str().unwrap_or_default()
            )),
            "files.order" => Some(format!(
                "{verb} {}",
                args["by"].as_str().unwrap_or_default()
            )),
            "files.hidden" | "files.preview" => Some(verb.to_string()),
            _ => None,
        }
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        let (arrivals, unlocked) = (self.arrivals.clone(), self.unlocked.clone());
        let shown_plans = self.shown_plans.clone();
        Box::pin(async move {
            Serving::new(ctx, arrivals, unlocked, shown_plans)
                .run()
                .await
        })
    }
}

enum Done {
    Listed {
        path: PathBuf,
        generation: u64,
        listing: io::Result<Listing>,
        facts: PlaceFacts,
    },
    Changed {
        path: PathBuf,
        generation: u64,
        entries: Vec<(OsString, Option<Entry>)>,
        facts: PlaceFacts,
    },
    Part(FolderPart),
    NamesLost {
        path: PathBuf,
        generation: u64,
    },
    InArchive {
        path: PathBuf,
        generation: u64,
        inside: archive::Inside,
    },
    ArchiveStep {
        archive: PathBuf,
        generation: u64,
        step: archive::Step,
    },
    Unpacked {
        path: PathBuf,
        reply: Reply,
        result: Result<archive::unpack::Copied, CmdError>,
    },
    Sidebar {
        topic: String,
        value: Value,
    },
    Templates {
        read: u64,
        listed: Value,
    },
    LocalRecents {
        topic: String,
        found: Option<Vec<Found>>,
    },
    DeviceRecents {
        topic: String,
        found: DeviceFinds,
    },
    Pick(Box<PickDone>),
    Paged {
        client: ClientId,
        asked: u64,
        result: Result<Value, CmdError>,
    },
    MemorySaved(io::Result<()>),
    Finished,
}

enum PickDone {
    Started {
        ticket: u64,
        reply: Reply,
        started: Result<(Request, PathBuf), CmdError>,
    },
    Checked {
        end: PickEnd,
        filter: Option<usize>,
        paths: Result<Vec<PathBuf>, CmdError>,
        reply: Reply,
    },
}

fn answered(reply: Reply, answer: Result<Value, CmdError>) -> Done {
    reply.send(answer);
    Done::Finished
}

fn failed(error: &impl ToString) -> CmdError {
    CmdError::new("failed", error.to_string())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_remembered_choices_replace_a_queued_one() {
        let args = json!({"path": "/a"});
        let files = Files {
            arrivals: ArrivalBoard::default(),
            unlocked: Unlocked::default(),
            shown_plans: ShownPlans::default(),
        };
        assert_eq!(
            files.latest_key("files.view", &args).as_deref(),
            Some("files.view /a")
        );
        assert_eq!(
            files.latest_key("files.hidden", &args).as_deref(),
            Some("files.hidden")
        );
        let order_by = |by: &str| files.latest_key("files.order", &json!({"by": by}));
        assert_ne!(order_by("picker"), order_by("explorer"));
        for verb in ["files.rename", "files.pin", "files.pick", "prompt.answer"] {
            assert_eq!(files.latest_key(verb, &args), None, "{verb}");
        }
    }
}
