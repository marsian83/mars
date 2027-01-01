use super::record::{modified_s, recorded};
use super::*;
use crate::modules::fileops::job::JobKind;
use crate::modules::fileops::job::ProblemCode;
use crate::modules::fileops::mounts::MountKind;
use crate::modules::fileops::placing::Placer;
use crate::modules::fileops::tests::{Scratch, work};
use std::ffi::OsStr;

#[test]
fn a_dead_jobs_pieces_go_and_what_was_cut_off_is_named() {
    let root = std::env::temp_dir().join(format!("mars-journal-{}", std::process::id()));
    fs::remove_dir_all(&root).ok();
    let journals = root.join("journal");
    let from = root.join("from");
    let into = root.join("into");
    let merged = into.join("Photos");
    for folder in [&from, &merged] {
        fs::create_dir_all(folder).unwrap();
    }
    for name in ["a", "b"] {
        fs::write(from.join(name), name).unwrap();
    }
    fs::write(into.join("a"), "a").unwrap();
    fs::create_dir_all(into.join(".b.mars-part-7/inside")).unwrap();
    fs::write(merged.join(".x.jpg.mars-part-7"), "half").unwrap();
    fs::write(merged.join(".y.jpg.mars-part-8"), "other job").unwrap();
    let request = Request {
        kind: JobKind::Copy,
        sources: vec![from.join("a"), from.join("b")],
        into: Some(into.clone()),
        window: None,
        on_clash: None,
        answered: Vec::new(),
        settled_clashes: Vec::new(),
        retrying: false,
        trashed: Vec::new(),
        permissions: None,
        edits: Vec::new(),
        partly_landed: Vec::new(),
        prints: Vec::new(),
        renaming: None,
        reveal: false,
    };
    let mut journal = Journal::begin(&journals, JobId(7), &request, 1.0).unwrap();
    journal.temp_folder(&merged).unwrap();
    journal.finished(&from.join("a")).unwrap();

    let cut = cut_off_jobs(&journals);

    assert_eq!(cut.len(), 1);
    assert_eq!(cut[0].id, JobId(7));
    let codes: Vec<_> = cut[0]
        .problems
        .iter()
        .map(|problem| (problem.code, problem.path.clone()))
        .collect();
    assert_eq!(codes, vec![(ProblemCode::CutOff, from.join("b"))]);
    assert!(!into.join(".b.mars-part-7").exists());
    assert!(!merged.join(".x.jpg.mars-part-7").exists());
    assert!(merged.join(".y.jpg.mars-part-8").exists());
    assert!(into.join("a").exists());
    assert!(cut_off_jobs(&journals).is_empty());
    fs::remove_dir_all(&root).ok();
}

fn pieces_of_7_and_8(folder: &Path) {
    fs::write(folder.join(".x.jpg.mars-part-7"), "half").unwrap();
    fs::write(folder.join(".y.jpg.mars-part-8"), "other job").unwrap();
}

fn only_job_8s_piece_is_left(folder: &Path) {
    assert!(!folder.join(".x.jpg.mars-part-7").exists());
    assert!(folder.join(".y.jpg.mars-part-8").exists());
}

#[test]
fn a_journal_from_an_older_build_with_fields_missing_still_has_its_pieces_removed() {
    let scratch = Scratch::new("journal-older");
    let journals = scratch.dir("journal");
    let merged = scratch.dir("into/Photos");
    pieces_of_7_and_8(&merged);
    let older = serde_json::json!({"job": 7, "kind": "copy", "temp_folders": [merged]});
    fs::write(journals.join("7.json"), older.to_string()).unwrap();

    let cut = cut_off_jobs(&journals);

    assert_eq!(cut.len(), 1);
    assert_eq!((cut[0].id, cut[0].kind.as_str()), (JobId(7), "copy"));
    only_job_8s_piece_is_left(&merged);
    assert!(!journals.join("7.json").exists());
}

#[test]
fn an_unreadable_journal_keeps_its_id_and_kind_says_it_was_cut_and_is_still_swept() {
    let scratch = Scratch::new("journal-torn");
    let journals = scratch.dir("journal");
    let merged = scratch.dir("into/Photos");
    pieces_of_7_and_8(&merged);
    let folder_line = serde_json::json!({"temp_folder": merged});
    let torn = format!("{{\"kind\": \"co\n{folder_line}\n{{\"finis");
    let journal = journals.join("7.copy.jsonl");
    fs::write(&journal, torn).unwrap();
    let written = modified_s(&journal);

    let cut = cut_off_jobs(&journals);

    assert_eq!(cut.len(), 1);
    assert_eq!((cut[0].id, cut[0].kind.as_str()), (JobId(7), "copy"));
    assert!(written > 0.0);
    assert!(
        (cut[0].started - written).abs() < 1e-3,
        "{}",
        cut[0].started
    );
    let problems: Vec<_> = cut[0]
        .problems
        .iter()
        .map(|problem| (problem.code, &problem.path))
        .collect();
    assert_eq!(problems, [(ProblemCode::CutOff, &journal)]);
    only_job_8s_piece_is_left(&merged);
    assert!(!journal.exists());
}

#[test]
fn a_journal_from_an_older_build_with_paths_as_byte_arrays_still_sweeps_its_into() {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    let scratch = Scratch::new("journal-bytes");
    let journals = scratch.dir("journal");
    let mut into_bytes = scratch.0.as_os_str().as_bytes().to_vec();
    into_bytes.extend_from_slice(b"/d\xe9j\xe0");
    let into = PathBuf::from(std::ffi::OsString::from_vec(into_bytes.clone()));
    fs::create_dir(&into).unwrap();
    pieces_of_7_and_8(&into);
    let source = [into_bytes.as_slice(), b"/../caf\xe9"].concat();
    let older = serde_json::json!({"kind": "copy", "sources": [source], "into": into_bytes, "started": 1.0});
    fs::write(journals.join("7.copy.jsonl"), format!("{older}\n")).unwrap();

    let cut = cut_off_jobs(&journals);

    assert_eq!(cut.len(), 1);
    let problems: Vec<_> = cut[0]
        .problems
        .iter()
        .map(|problem| (problem.code, problem.path.as_os_str().as_bytes()))
        .collect();
    assert_eq!(problems, [(ProblemCode::CutOff, source.as_slice())]);
    only_job_8s_piece_is_left(&into);
}

fn copy_into(into: PathBuf) -> Request {
    Request {
        kind: JobKind::Copy,
        sources: Vec::new(),
        into: Some(into),
        window: None,
        on_clash: None,
        answered: Vec::new(),
        settled_clashes: Vec::new(),
        retrying: false,
        trashed: Vec::new(),
        permissions: None,
        edits: Vec::new(),
        partly_landed: Vec::new(),
        prints: Vec::new(),
        renaming: None,
        reveal: false,
    }
}

#[test]
fn a_folder_is_on_disk_in_the_journal_before_a_piece_goes_in_it() {
    let scratch = Scratch::new("journal-synced");
    let journals = scratch.dir("journal");
    let request = copy_into(scratch.join("into"));
    let mut journal = Journal::begin(&journals, JobId(7), &request, 1.0).unwrap();
    assert!(journal.synced_at.is_none());

    journal.temp_folder(&scratch.join("into/Photos")).unwrap();

    assert!(journal.synced_at.is_some());
}

#[test]
fn a_new_folder_adds_one_line_and_a_known_one_writes_nothing() {
    let scratch = Scratch::new("journal-lines");
    let journals = scratch.dir("journal");
    let request = copy_into(scratch.join("into"));
    let mut journal = Journal::begin(&journals, JobId(7), &request, 1.0).unwrap();
    for _ in 0..3 {
        for name in ["a", "b"] {
            journal.temp_folder(&scratch.join(name)).unwrap();
        }
    }

    let journal = journals.join("7.copy.jsonl");
    let text = fs::read_to_string(&journal).unwrap();
    assert_eq!(text.lines().count(), 3);
    let folders = recorded(&journal, "copy").temp_folders;
    assert_eq!(folders.len(), 2);
}

#[test]
fn a_retry_sweeps_what_its_first_run_left_and_a_later_cut_still_finds_those_folders() {
    let scratch = Scratch::new("journal-retry");
    let journals = scratch.dir("journal");
    let merged = scratch.dir("into/Photos");
    let request = copy_into(scratch.join("into"));
    let ran = |merged: Option<&Path>| {
        let (work, _noted, _owner) = work(request.clone(), None);
        let work = work.for_job(Some((journals.clone(), 1.0)), None);
        work.begin_journal();
        if let Some(merged) = merged {
            work.journal_temp_folder(merged);
        }
    };
    ran(Some(&merged));
    fs::write(merged.join(".x.jpg.mars-part-1"), "first run's half").unwrap();
    fs::write(merged.join(".y.jpg.mars-part-8"), "other job").unwrap();

    ran(None);

    assert!(!merged.join(".x.jpg.mars-part-1").exists());
    fs::write(merged.join(".z.jpg.mars-part-1"), "retry's half").unwrap();
    let cut = cut_off_jobs(&journals);
    assert_eq!(cut.len(), 1);
    assert!(!merged.join(".z.jpg.mars-part-1").exists());
    assert!(merged.join(".y.jpg.mars-part-8").exists());
}

#[test]
fn a_folder_first_set_aside_in_is_still_synced_before_a_temp_name_goes_in_it() {
    let scratch = Scratch::new("journal-aside-then-temp");
    let journals = scratch.dir("journal");
    let request = copy_into(scratch.join("into"));
    let mut journal = Journal::begin(&journals, JobId(7), &request, 1.0).unwrap();
    let folder = scratch.join("into/Photos");
    journal.aside_folder(&folder).unwrap();
    assert!(journal.synced_at.is_none());

    journal.temp_folder(&folder).unwrap();

    assert!(journal.synced_at.is_some());
    let text = fs::read_to_string(journals.join("7.copy.jsonl")).unwrap();
    assert_eq!(text.lines().count(), 2);
}

#[test]
fn a_file_set_aside_under_a_cut_name_comes_back_with_a_row_naming_where_it_went() {
    let scratch = Scratch::new("journal-aside-cut");
    let journals = scratch.dir("journal");
    let from = scratch.dir("from");
    let name = format!("{}.txt", "é".repeat(124));
    let placer = Placer::new(JobId(7), MountKind::of(&from));
    let aside = placer.aside_name(OsStr::new(&name));
    fs::write(from.join(&aside), "mine").unwrap();
    let moved = copy_into(scratch.join("into"));
    let mut journal = Journal::begin(&journals, JobId(7), &moved, 1.0).unwrap();
    journal.aside_folder(&from).unwrap();

    let cut = cut_off_jobs(&journals);

    let came_back = placer.aside_of(&aside).unwrap();
    assert!(came_back.len() < name.len());
    assert_eq!(fs::read_to_string(from.join(came_back)).unwrap(), "mine");
    let problems: Vec<_> = cut[0]
        .problems
        .iter()
        .map(|problem| (problem.code, problem.path.clone()))
        .collect();
    assert_eq!(problems, [(ProblemCode::CutOff, from.join(came_back))]);
}

#[test]
fn a_retry_after_a_torn_last_line_starts_its_lines_on_a_new_line() {
    let scratch = Scratch::new("journal-torn-tail");
    let journals = scratch.dir("journal");
    let request = copy_into(scratch.join("into"));
    let mut journal = Journal::begin(&journals, JobId(7), &request, 1.0).unwrap();
    journal.temp_folder(&scratch.join("a")).unwrap();
    journal.file.write_all(br#"{"temp_folder":"/ha"#).unwrap();
    drop(journal);

    let mut journal = Journal::begin(&journals, JobId(7), &request, 2.0).unwrap();
    journal.temp_folder(&scratch.join("b")).unwrap();

    let folders: Vec<PathBuf> = recorded(&journals.join("7.copy.jsonl"), "copy")
        .temp_folders
        .into_iter()
        .map(PathBuf::from)
        .collect();
    assert_eq!(folders, [scratch.join("a"), scratch.join("b")]);
}

#[test]
fn a_replace_the_retry_named_is_not_named_again_by_a_later_cut() {
    let scratch = Scratch::new("journal-retry-replace");
    let journals = scratch.dir("journal");
    let into = scratch.dir("into");
    let request = copy_into(into.clone());
    let mut journal = Journal::begin(&journals, JobId(7), &request, 1.0).unwrap();
    journal.replacing(&into.join("a.txt")).unwrap();
    drop(journal);

    let at_retry = earlier_run_swept(&journals, JobId(7), JobKind::Copy);
    Journal::begin(&journals, JobId(7), &request, 2.0).unwrap();
    let cut = cut_off_jobs(&journals);

    let codes: Vec<_> = at_retry.iter().map(|problem| problem.code).collect();
    assert_eq!(codes, [ProblemCode::CutOff]);
    assert!(cut[0].problems.is_empty(), "{:?}", cut[0].problems);
}
