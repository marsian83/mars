use std::env;
use std::fs;
use std::mem::MaybeUninit;
use std::os::fd::OwnedFd;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use rustix::fs::inotify::{self, CreateFlags, ReadFlags, WatchFlags};
use rustix::process::{Resource, Rlimit};

use super::super::files::archive::unlocked::Unlocked;
use super::super::files::trash::steps::{self, Step};
use super::super::files::trash::{self, InfoFileRoom, TrashPlace};
use super::job::{JobId, JobKind, ProblemCode};
use super::job_life::Starting;
use super::job_row::Job;
use super::tests;
use super::trash_batch_tests::{Drive, emptied_in_time, originals, rounds};
use super::undo::{UndoPlan, Undoable};
use super::undo_tests::{problems, request};
use super::work::{Note, Work};
use super::worker;
use crate::util::fingerprint::Fingerprint;
use crate::util::jobs::StopOnDrop;

const BIG_JOBS_AT_ONCE: usize = 14;
const ITEMS_OF_A_BIG_JOB: usize = 300;
const HALF_OF_WHAT_THE_CORE_MAY_OPEN: usize = 512;
const WITHOUT_THREADS: &str = "MARS_TEST_WITHOUT_THREADS";

struct Running {
    work: Work,
    noted: tokio::sync::mpsc::UnboundedReceiver<(JobId, Note)>,
    owner: StopOnDrop,
}

impl Running {
    fn new(drive: &Drive, room: &InfoFileRoom, kind: JobKind, sources: &[PathBuf]) -> Running {
        let made = |path: &PathBuf| Undoable::Made {
            path: path.clone(),
            print: Fingerprint::read(path).unwrap(),
            folder: false,
        };
        let (request, undoing) = if kind == JobKind::Undo {
            let plan = UndoPlan {
                undoes: Some(JobKind::Copy),
                items: sources.iter().map(made).collect(),
            };
            (request(kind, Vec::new(), None), Some(Arc::new(plan)))
        } else {
            (request(kind, sources.to_vec(), None), None)
        };
        let (work, noted, owner) = tests::work(request, None);
        let work = work
            .trashing_into(TrashPlace::Drive {
                top: drive.top.clone(),
            })
            .sharing_info_files(room.clone())
            .for_job(None, undoing);
        Running { work, noted, owner }
    }

    fn ran(mut self) -> Vec<Note> {
        worker::run(&self.work);
        let mut notes = Vec::new();
        while let Ok((_, note)) = self.noted.try_recv() {
            notes.push(note);
        }
        notes
    }
}

fn open_files_under(folder: &Path) -> usize {
    fs::read_dir("/proc/self/fd")
        .unwrap()
        .filter_map(|held| fs::read_link(held.ok()?.path()).ok())
        .filter(|file| file.starts_with(folder))
        .count()
}

pub(super) fn within_a_minute(happened: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_mins(1);
    while !happened() {
        if Instant::now() > deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(2));
    }
    true
}

#[test]
fn fourteen_big_jobs_with_a_batch_open_at_once_leave_the_core_half_of_its_open_files() {
    let drive = Drive::new("fourteen");
    let room = InfoFileRoom::default();
    let holding = Arc::new(AtomicUsize::new(0));
    let most = Arc::new(AtomicUsize::new(0));
    let counted = Arc::new(AtomicBool::new(false));
    thread::scope(|scope| {
        for job in 0..BIG_JOBS_AT_ONCE {
            let sources = drive.files(&format!("folder-{job}"), ITEMS_OF_A_BIG_JOB);
            let kind = if job % 2 == 0 {
                JobKind::Trash
            } else {
                JobKind::Undo
            };
            let (drive, room) = (&drive, &room);
            let (holding, most, counted) = (
                Arc::clone(&holding),
                Arc::clone(&most),
                Arc::clone(&counted),
            );
            scope.spawn(move || {
                let info = drive.trash().join("info");
                let mut first = true;
                steps::on_synced(move || {
                    if !std::mem::take(&mut first) {
                        return;
                    }
                    if holding.fetch_add(1, Ordering::SeqCst) + 1 == BIG_JOBS_AT_ONCE {
                        most.store(open_files_under(&info), Ordering::SeqCst);
                        counted.store(true, Ordering::SeqCst);
                    }
                    within_a_minute(|| counted.load(Ordering::SeqCst));
                });
                let notes = Running::new(drive, room, kind, &sources).ran();
                assert!(problems(&notes).is_empty(), "{:?}", problems(&notes));
            });
        }
    });

    let most = most.load(Ordering::SeqCst);
    assert!(
        (BIG_JOBS_AT_ONCE..=HALF_OF_WHAT_THE_CORE_MAY_OPEN).contains(&most),
        "{most}"
    );
    let all = BIG_JOBS_AT_ONCE * ITEMS_OF_A_BIG_JOB;
    assert_eq!(drive.names_in("files").len(), all);
    assert_eq!(drive.names_in("info").len(), all);
}

#[test]
fn canceled_and_crashed_jobs_give_their_share_of_open_info_files_back() {
    let drive = Drive::new("given-back");
    let room = InfoFileRoom::default();
    for ended in 0..6 {
        let sources = drive.files(&format!("ended-{ended}"), 200);
        let running = Running::new(&drive, &room, JobKind::Trash, &sources);
        let stop = running.owner.flag();
        let crashed = thread::scope(|scope| {
            let job = scope.spawn(move || {
                steps::on_synced(move || {
                    assert!(ended % 2 == 0, "a bug inside the job");
                    stop.set();
                });
                running.ran()
            });
            job.join().is_err()
        });
        assert_eq!(crashed, ended % 2 == 1);
    }
    assert!(drive.names_in("info").is_empty());

    let sources = drive.files("folder", 128);
    steps::taken();
    let notes = Running::new(&drive, &room, JobKind::Trash, &sources).ran();

    assert_eq!(originals(notes), sources);
    assert_eq!(
        rounds(&steps::taken()),
        [(Step::Synced, 128), (Step::Moved, 128)]
    );
}

#[test]
fn a_paused_undo_holds_no_info_file_goes_on_after_resume_and_stops_at_a_cancel() {
    let drive = Drive::new("undo-paused");
    let copies = drive.files("folder", 300);
    let running = Running::new(&drive, &InfoFileRoom::default(), JobKind::Undo, &copies);
    let pause = running.work.pause_gate();
    let stop = running.owner.flag();
    let (paused, seen) = mpsc::channel();
    let watcher = thread::spawn({
        let (pause, info) = (pause.clone(), drive.trash().join("info"));
        move || {
            seen.recv().unwrap();
            let let_go = emptied_in_time(&info);
            pause.resume();
            seen.recv().unwrap();
            let only_the_moved = within_a_minute(|| fs::read_dir(&info).unwrap().count() == 200);
            stop.set();
            pause.wake();
            (let_go, only_the_moved)
        }
    });
    let mut pausing = Some((pause.clone(), paused.clone()));
    steps::on_synced(move || {
        if let Some((pause, paused)) = pausing.take() {
            pause.pause();
            paused.send(()).unwrap();
        }
    });
    let mut moved = 0;
    steps::on_moved(move || {
        moved += 1;
        if moved == 200 {
            pause.pause();
            paused.send(()).unwrap();
        }
    });

    let notes = running.ran();
    steps::on_synced(|| {});
    steps::on_moved(|| {});

    assert_eq!(
        watcher.join().unwrap(),
        (true, true),
        "a paused undo held info files"
    );
    assert!(problems(&notes).is_empty(), "{:?}", problems(&notes));
    assert_eq!(drive.names_in("files").len(), 200);
    assert_eq!(drive.names_in("info").len(), 200);
    assert!(copies[..200].iter().all(|copy| !copy.exists()));
    assert!(copies[200..].iter().all(|copy| copy.exists()));
}

#[test]
fn a_pause_while_a_batch_is_written_or_about_to_be_synced_does_not_wait_for_the_rest_of_it() {
    for pausing_item in [10, 128] {
        let drive = Drive::new(&format!("paused-at-{pausing_item}"));
        let copies = drive.files("folder", 300);
        let mut running = Running::new(&drive, &InfoFileRoom::default(), JobKind::Undo, &copies);
        let (pause, stop) = (running.work.pause_gate(), running.owner.flag());
        let (paused, seen) = mpsc::channel();
        let (looked_at, place) = (Arc::new(AtomicUsize::new(0)), drive.top.clone());
        running.work = running.work.trashing_each_into({
            let (pause, looked_at) = (pause.clone(), Arc::clone(&looked_at));
            move |_| {
                if looked_at.fetch_add(1, Ordering::SeqCst) + 1 == pausing_item {
                    pause.pause();
                    paused.send(()).unwrap();
                }
                TrashPlace::Drive { top: place.clone() }
            }
        });
        let watcher = thread::spawn({
            let info = drive.trash().join("info");
            move || {
                seen.recv().unwrap();
                let let_go = emptied_in_time(&info);
                stop.set();
                pause.wake();
                let_go
            }
        });
        steps::taken();

        running.ran();

        assert!(watcher.join().unwrap(), "a paused undo held info files");
        assert_eq!(rounds(&steps::taken()), []);
        assert_eq!(looked_at.load(Ordering::SeqCst), pausing_item);
        assert!(copies.iter().all(|copy| copy.exists()));
    }
}

#[test]
fn a_retry_skips_what_is_gone_and_names_what_it_cannot_look_at() {
    if rustix::process::getuid().is_root() {
        return;
    }
    for kind in [JobKind::Trash, JobKind::Copy] {
        let drive = Drive::new(&format!("retry-{kind:?}"));
        let closed = drive.files("closed", 1).remove(0);
        let gone = drive.top.join("closed-not/gone.txt");
        fs::create_dir_all(gone.parent().unwrap()).unwrap();
        let into = drive.top.join("into");
        fs::create_dir_all(&into).unwrap();
        let into = (kind == JobKind::Copy).then_some(into.as_path());
        let mut request = request(kind, vec![gone, closed.clone()], into);
        request.retrying = true;
        fs::set_permissions(drive.top.join("closed"), fs::Permissions::from_mode(0o400)).unwrap();
        let (work, mut noted, _owner) = tests::work(request, None);
        let work = work.trashing_into(TrashPlace::Drive {
            top: drive.top.clone(),
        });

        worker::run(&work);

        let mut notes = Vec::new();
        while let Ok((_, note)) = noted.try_recv() {
            notes.push(note);
        }
        assert_eq!(
            problems(&notes),
            [(ProblemCode::Denied, closed)],
            "{kind:?}"
        );
    }
}

#[test]
fn a_batch_is_synced_before_it_moves_even_when_no_thread_can_start() {
    if rustix::process::getuid().is_root() {
        return;
    }
    if env::var_os(WITHOUT_THREADS).is_none() {
        let test = concat!(
            module_path!(),
            "::a_batch_is_synced_before_it_moves_even_when_no_thread_can_start"
        );
        let ran = Command::new(env::current_exe().unwrap())
            .args([test.split_once("::").unwrap().1, "--exact"])
            .env(WITHOUT_THREADS, "yes")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&ran.stdout);
        assert!(ran.status.success() && said.contains("1 passed"), "{said}");
        return;
    }
    let drive = Drive::new("no-threads");
    let sources = drive.files("folder", 100);
    let hard = rustix::process::getrlimit(Resource::Nproc).maximum;
    let none_more = Rlimit {
        current: Some(1),
        maximum: hard,
    };
    rustix::process::setrlimit(Resource::Nproc, none_more).unwrap();
    assert!(thread::Builder::new().spawn(|| {}).is_err());
    steps::taken();
    steps::side_by_side_taken();

    let notes = Running::new(&drive, &InfoFileRoom::default(), JobKind::Trash, &sources).ran();

    assert!(problems(&notes).is_empty(), "{:?}", problems(&notes));
    assert_eq!(
        rounds(&steps::taken()),
        [(Step::Synced, 100), (Step::Moved, 100)]
    );
    assert_eq!(steps::side_by_side_taken(), [1]);
    assert_eq!(drive.names_in("files").len(), 100);
}

fn info_files_made_before_the_first_move(watch: &OwnedFd, prefix: &str) -> usize {
    let mut room = [MaybeUninit::uninit(); 4096];
    let mut events = inotify::Reader::new(watch, &mut room);
    let mut made = 0;
    while let Ok(event) = events.next() {
        let ours = event
            .file_name()
            .is_some_and(|name| name.to_bytes().starts_with(prefix.as_bytes()));
        if ours && event.events().contains(ReadFlags::MOVED_TO) {
            break;
        }
        made += usize::from(ours);
    }
    made
}

#[tokio::test]
async fn a_started_job_shares_the_room_for_open_info_files_with_the_jobs_beside_it() {
    let scratch = tests::Scratch::new("shared-room");
    let sources: Vec<PathBuf> = (0..200)
        .map(|at| {
            let path = scratch.join(format!("shared-room-{at:03}.txt"));
            fs::write(&path, "words").unwrap();
            path
        })
        .collect();
    trash::usable_in(TrashPlace::Home, &sources[0]).unwrap();
    let watch = inotify::init(CreateFlags::NONBLOCK).unwrap();
    for (part, flags) in [
        ("info", WatchFlags::CREATE),
        ("files", WatchFlags::MOVED_TO),
    ] {
        inotify::add_watch(&watch, trash::home_trash().join(part), flags).unwrap();
    }
    let room = InfoFileRoom::default();
    let _another_jobs_batch = room.for_batch_of(ITEMS_OF_A_BIG_JOB);
    let paths: Vec<&Path> = sources.iter().map(PathBuf::as_path).collect();
    let mut job = Job::new(
        JobId(1),
        tests::request(JobKind::Trash, &paths, None),
        None,
        0.0,
    );
    let (notes, mut noted) = tokio::sync::mpsc::unbounded_channel();

    job.start(&Starting {
        notes: &notes,
        journal_folder: &scratch.dir("journal"),
        unlocked: &Unlocked::default(),
        info_files: &room,
    });
    while !matches!(noted.recv().await, Some((_, Note::Ended(_)))) {}

    assert!(sources.iter().all(|path| !path.exists()));
    assert_eq!(
        info_files_made_before_the_first_move(&watch, "shared-room-"),
        64
    );
}
