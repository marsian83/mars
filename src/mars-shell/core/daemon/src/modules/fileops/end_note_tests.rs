use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::end_note::{self, ANSWERED};
use super::job::{Halt, JobId, JobKind, Phase, Problem, ProblemCode};
use super::job_row::Job;
use super::summary;
use super::tests::request;
use super::work::End;

fn job(kind: JobKind, phase: Phase, codes: &[ProblemCode]) -> Job {
    let source = Path::new("/home/me/a.jpg");
    let mut job = Job::new(
        JobId(7),
        request(kind, &[source], Some(Path::new("/media/usb"))),
        None,
        0.0,
    );
    job.phase = phase;
    job.problems = codes
        .iter()
        .map(|code| Problem {
            path: source.to_path_buf(),
            code: *code,
            msg: format!("{code} happened"),
        })
        .collect();
    job
}

fn text(note: &Value, field: &str) -> String {
    note[field].as_str().unwrap_or_default().to_string()
}

#[test]
fn a_clean_end_a_cancel_and_a_cut_off_job_send_no_note() {
    for phase in [Phase::Done, Phase::Canceled, Phase::Running] {
        assert!(end_note::note_of(&job(JobKind::Copy, phase, &[])).is_none());
    }
    for phase in [Phase::Canceled, Phase::Interrupted] {
        let troubled = job(JobKind::Copy, phase, &[ProblemCode::Denied]);
        assert!(end_note::note_of(&troubled).is_none(), "{phase:?}");
    }
}

#[test]
fn a_copy_with_problems_counts_what_couldnt_be_copied() {
    let ended = job(
        JobKind::Copy,
        Phase::Done,
        &[ProblemCode::Denied, ProblemCode::Gone, ProblemCode::TooBig],
    );
    let note = end_note::note_of(&ended).expect("a note");
    assert_eq!(text(&note, "summary"), "Copy finished with problems");
    assert_eq!(text(&note, "body"), "3 items couldn't be copied");
    assert_eq!(text(&note, "key"), "mars-fileops-7");
    assert_eq!(text(&note, "answer_to"), ANSWERED);
    assert_eq!(note["actions"], json!([["show", "Show"]]));
}

#[test]
fn renamed_stripped_and_left_in_both_items_are_named_apart() {
    let mut ended = job(
        JobKind::Move,
        Phase::Done,
        &[
            ProblemCode::KeptBoth,
            ProblemCode::Metadata,
            ProblemCode::Metadata,
            ProblemCode::Denied,
        ],
    );
    ended.left_in_both = vec![PathBuf::from("/home/me/b")];
    let note = end_note::note_of(&ended).expect("a note");
    assert_eq!(
        text(&note, "body"),
        "1 item couldn't be moved\n1 item kept under a new name\n\
         2 items lost some details, such as dates\n1 item left in both places"
    );
}

#[test]
fn a_move_that_only_left_items_in_both_places_still_tells() {
    let mut ended = job(JobKind::Move, Phase::Done, &[]);
    ended.left_in_both = vec![PathBuf::from("/home/me/b"), PathBuf::from("/home/me/c")];
    let note = end_note::note_of(&ended).expect("a note");
    assert_eq!(text(&note, "body"), "2 items left in both places");
}

#[test]
fn a_row_lists_the_first_items_left_in_both_places_and_counts_them_all() {
    let mut ended = job(JobKind::Move, Phase::Done, &[]);
    ended.left_in_both = vec![PathBuf::from("/home/me/b"); 60];
    let row = ended.row(std::time::Instant::now(), None, None);
    assert_eq!(row["left_in_both"].as_array().map(Vec::len), Some(50));
    assert_eq!(row["outcome"], json!(["60 items left in both places"]));
}

#[test]
fn a_failed_job_says_why_it_stopped() {
    let mut failed = job(JobKind::Trash, Phase::Failed, &[ProblemCode::Denied]);
    failed.problems.push(Problem {
        path: PathBuf::from("/media/usb"),
        code: ProblemCode::NoSpace,
        msg: "The drive is full".into(),
    });
    let note = end_note::note_of(&failed).expect("a note");
    assert_eq!(text(&note, "summary"), "Move to Trash failed");
    assert_eq!(text(&note, "body"), "The drive is full");
}

#[test]
fn a_job_that_told_what_room_it_needs_isnt_also_told_the_drive_is_full() {
    let mut told = job(
        JobKind::ArchiveEdit,
        Phase::Scanning,
        &[ProblemCode::NoSpace],
    );
    told.end(End::Halted(Halt::Told));
    assert_eq!(told.phase, Phase::Failed);
    let note = end_note::note_of(&told).expect("a note");
    assert_eq!(text(&note, "body"), "no_space happened");
    assert_eq!(told.problems.len(), 1);

    let mut silent = job(JobKind::Copy, Phase::Running, &[ProblemCode::Denied]);
    silent.end(End::Halted(Halt::NoSpace));
    let note = end_note::note_of(&silent).expect("a note");
    assert_eq!(text(&note, "body"), "The drive is full");
}

#[test]
fn only_the_show_action_opens_the_jobs() {
    assert!(end_note::asks_to_show(&json!({"id": 3, "key": "show"})));
    assert!(!end_note::asks_to_show(&json!({"id": 3, "key": "default"})));
    assert!(!end_note::asks_to_show(&json!({"id": 3})));
}

#[test]
fn rows_waiting_for_the_user_are_the_ended_kept_and_the_cut_off() {
    let waits = |job: &Job| job.waits_for_the_user();
    assert!(waits(&job(
        JobKind::Copy,
        Phase::Done,
        &[ProblemCode::Denied]
    )));
    assert!(waits(&job(JobKind::Copy, Phase::Interrupted, &[])));
    assert!(waits(&job(
        JobKind::Copy,
        Phase::Canceled,
        &[ProblemCode::Failed]
    )));
    assert!(!waits(&job(JobKind::Copy, Phase::Done, &[])));
    assert!(!waits(&job(
        JobKind::Copy,
        Phase::Running,
        &[ProblemCode::Denied]
    )));
}

#[test]
fn the_summary_carries_the_troubled_count() {
    let shown = summary::summary(&[], 2);
    assert_eq!(shown["troubled"], 2);
    assert_eq!(shown["active"], 0);
}

fn actions_of(job: &Job) -> Value {
    job.row(std::time::Instant::now(), None, None)["actions"].clone()
}

#[test]
fn a_row_offers_only_what_core_takes_in_its_state() {
    let mut queued = job(JobKind::Copy, Phase::Queued, &[]);
    assert_eq!(actions_of(&queued), json!(["cancel"]));
    queued.waits_for = Some(JobId(3));
    assert_eq!(actions_of(&queued), json!(["start_now", "cancel"]));
    let mut running = job(JobKind::Copy, Phase::Running, &[]);
    assert_eq!(actions_of(&running), json!(["pause", "cancel"]));
    running.paused = true;
    assert_eq!(actions_of(&running), json!(["resume", "cancel"]));
    let asking = job(JobKind::Copy, Phase::Asking, &[]);
    assert_eq!(actions_of(&asking), json!(["cancel"]));
    let troubled = job(JobKind::Copy, Phase::Done, &[ProblemCode::Denied]);
    assert_eq!(actions_of(&troubled), json!(["retry", "dismiss"]));
    let mut left = job(JobKind::Move, Phase::Done, &[]);
    left.left_in_both = vec![PathBuf::from("/home/me/b")];
    assert_eq!(actions_of(&left), json!(["dismiss"]));
    let failed = job(JobKind::Copy, Phase::Failed, &[ProblemCode::NoSpace]);
    assert_eq!(actions_of(&failed), json!(["retry", "dismiss"]));
}

#[test]
fn a_cut_off_row_continues_only_for_kinds_that_can() {
    for kind in [JobKind::Copy, JobKind::Trash, JobKind::Extract] {
        let cut = job(kind, Phase::Interrupted, &[ProblemCode::CutOff]);
        assert_eq!(actions_of(&cut), json!(["continue", "discard"]), "{kind:?}");
    }
    for kind in [
        JobKind::Undo,
        JobKind::Restore,
        JobKind::Purge,
        JobKind::Empty,
        JobKind::Permissions,
        JobKind::ArchiveEdit,
    ] {
        let cut = job(kind, Phase::Interrupted, &[ProblemCode::CutOff]);
        assert_eq!(actions_of(&cut), json!(["dismiss"]), "{kind:?}");
    }
}

#[test]
fn the_row_outcome_uses_the_notes_words() {
    let cut = job(
        JobKind::Copy,
        Phase::Interrupted,
        &[ProblemCode::CutOff, ProblemCode::CutOff],
    );
    assert_eq!(
        end_note::outcome(&cut),
        vec!["2 items cut off when the shell stopped"]
    );
    let bare = job(JobKind::Copy, Phase::Interrupted, &[]);
    assert_eq!(
        end_note::outcome(&bare),
        vec!["Cut off when the shell stopped"]
    );
    let clean = job(JobKind::Copy, Phase::Done, &[]);
    assert!(end_note::outcome(&clean).is_empty());
    let running = job(JobKind::Copy, Phase::Running, &[ProblemCode::Denied]);
    assert!(end_note::outcome(&running).is_empty());
}

#[test]
fn a_picker_job_with_problems_sends_no_note_and_leaves_the_bar_when_it_ends() {
    for phase in [Phase::Done, Phase::Failed] {
        let mut picked = job(JobKind::Delete, phase, &[ProblemCode::Changed]);
        picked.request.window = Some("picker-p4".into());
        assert!(end_note::note_of(&picked).is_none());
        assert!(!picked.kept_until_dismissed());
        assert!(!picked.waits_for_the_user());
        picked.request.window = Some("files-41-2".into());
        assert!(end_note::note_of(&picked).is_some());
        assert!(picked.waits_for_the_user());
    }
}
