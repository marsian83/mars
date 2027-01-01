mod admission;
mod archive_calls;
mod archive_editing;
mod archive_edits;
mod changing_modes;
mod clash_list;
mod clip;
mod commands;
mod compressing;
mod copied;
mod durable;
mod end_note;
mod extracting;
pub(crate) mod fat;
mod file_data;
mod folder_renames;
mod helped_job;
mod info_ahead;
mod job;
pub(crate) mod job_child;
mod job_life;
mod job_row;
mod journal;
mod lane;
mod manifest;
mod metadata;
pub mod mounts;
mod placing;
mod plan;
mod progress;
mod purging;
mod putting_aside;
mod removing;
mod renaming;
mod restoring;
mod serving;
mod staging;
mod summary;
mod trash_batches;
mod trashed;
mod tree_copy;
mod tree_move;
mod undo;
mod undoing;
mod walking;
mod went_in;
mod work;
mod worker;

#[cfg(test)]
mod admission_tests;
#[cfg(test)]
mod archive_edit_tests;
#[cfg(test)]
mod clip_tests;
#[cfg(test)]
mod compress_tests;
#[cfg(test)]
mod crash_replace_tests;
#[cfg(test)]
mod crash_tests;
#[cfg(test)]
mod crash_undo_tests;
#[cfg(test)]
mod empty_tests;
#[cfg(test)]
mod end_note_tests;
#[cfg(test)]
mod extract_stream_tests;
#[cfg(test)]
mod extract_tests;
#[cfg(test)]
mod helped_job_tests;
#[cfg(test)]
mod leftover_tests;
#[cfg(test)]
mod move_scan_tests;
#[cfg(test)]
mod new_file_tests;
#[cfg(test)]
mod picker_trash_tests;
#[cfg(test)]
mod rename_tests;
#[cfg(test)]
mod replace_tests;
#[cfg(test)]
mod rerun_tests;
#[cfg(test)]
mod row_states_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod together_tests;
#[cfg(test)]
mod trash_batch_tests;
#[cfg(test)]
mod trash_room_tests;
#[cfg(test)]
mod trash_tests;
#[cfg(test)]
mod undo_tests;
#[cfg(test)]
mod wire_names_tests;

use mars_core_proto::Kind;

use super::files::archive::unlocked::Unlocked;
use super::files::renaming::ShownPlans;
use crate::module::{BoxFuture, Ctx, Module};
use crate::util::arrivals::ArrivalBoard;
use crate::util::trash_news::TrashNews;
pub use clip::CLIPBOARD_TYPES;
use serving::Serving;

const TOPIC: &str = "fileops.jobs";
const SUMMARY: &str = "fileops.summary";

pub struct FileOps {
    pub arrivals: ArrivalBoard,
    pub unlocked: Unlocked,
    pub trash_news: TrashNews,
    pub shown_plans: ShownPlans,
}

impl Module for FileOps {
    fn id(&self) -> &'static str {
        "fileops"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            (TOPIC.to_string(), Kind::List),
            (SUMMARY.to_string(), Kind::State),
            (format!("{}*", clash_list::TOPIC_FAMILY), Kind::List),
        ]
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        let (arrivals, unlocked) = (self.arrivals.clone(), self.unlocked.clone());
        let (trash_news, shown_plans) = (self.trash_news.clone(), self.shown_plans.clone());
        Box::pin(async move {
            Serving::new(ctx, arrivals, unlocked, trash_news, shown_plans)
                .run()
                .await
        })
    }
}
