use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, UNIX_EPOCH};

use mars_core_proto::Kind;
use serde_json::Value;
use tokio::task::JoinSet;

use super::Done;
use super::filter::{FilterName, RowFilter};
use super::folder_read::FolderRead;
use super::folders::{self, FolderView, Folders, PlaceFacts, Publishing};
use super::left_folders::FORGOTTEN_AFTER;
use super::listing::{Contents, Entry, Listing};
use super::memory::Memory;
use super::mime::{Kind as FileKind, MimeDb};
use super::special::SpecialDirs;
use super::watching::Watches;
use crate::hub::Hub;
use crate::module::{BoxFuture, Ctx, Host, Module};
use crate::options::{Options, Profile};
use crate::util::arrivals::{self, Arrival, ArrivalBoard};
use crate::util::inotify::{Inotify, Watch};
use crate::util::jobs::StopOnDrop;
use mars_core_testkit::DeadMount;

const COPYING: &str = "files.test_copying";
const BIG: &str = "files.test_big";
const PLACE: &str = "files.test_place";
const STREAMED_ENTRIES: usize = 5_000;
const BIG_FOLDER_ENTRIES: usize = 20_000;
const TICKS: u32 = 10;

struct TopicsOnly;

impl Module for TopicsOnly {
    fn id(&self) -> &'static str {
        "files"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        let fuzzed = FUZZED_VIEWS.iter().map(|(topic, ..)| *topic).chain([FRESH]);
        [COPYING, BIG]
            .into_iter()
            .chain(fuzzed)
            .map(|topic| (topic.to_string(), Kind::List))
            .chain([(PLACE.to_string(), Kind::State)])
            .collect()
    }

    fn run(&self, _ctx: Ctx) -> BoxFuture {
        Box::pin(std::future::pending())
    }
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let root =
            std::env::temp_dir().join(format!("mars-core-folders-{}-{name}", std::process::id()));
        fs::remove_dir_all(&root).ok();
        fs::create_dir_all(&root).unwrap();
        Scratch(root)
    }

    fn folder(&self, name: &str) -> PathBuf {
        let folder = self.0.join(name);
        fs::create_dir_all(&folder).unwrap();
        folder
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok();
    }
}

struct Shown {
    hub: Hub,
    ctx: Ctx,
    folders: Folders,
    board: ArrivalBoard,
    mime: Arc<MimeDb>,
    memory: Memory,
    special: SpecialDirs,
}

impl Shown {
    fn new() -> Shown {
        let opts = Options {
            profile: Profile::Test,
            dir: PathBuf::new(),
            socket: PathBuf::new(),
            front: PathBuf::new(),
            pidfile: PathBuf::new(),
            observe: false,
            allow: BTreeSet::new(),
            modules: None,
            die_with_parent: false,
            stall_check: Duration::from_secs(1),
        };
        let hub = Hub::new(&opts);
        let module: Arc<dyn Module> = Arc::new(TopicsOnly);
        hub.declare_module(&module);
        let host = Host {
            hub: hub.clone(),
            opts: Arc::new(opts),
        };
        let ctx = Ctx::new("files", &host, hub.mailbox("files").unwrap());
        Shown {
            hub,
            ctx,
            folders: Folders::default(),
            board: ArrivalBoard::default(),
            mime: Arc::new(MimeDb::from_folders(vec![PathBuf::from("/usr/share/mime")])),
            memory: Memory::default(),
            special: SpecialDirs::read(),
        }
    }

    async fn open(&mut self, topic: &str, path: &Path) {
        let view = FolderView {
            order: "name".parse().unwrap(),
            hidden_shown: false,
            filter: FilterName::All,
            path: path.to_path_buf(),
        };
        let mut jobs = JoinSet::new();
        self.folders.open_view(topic, view, &mut jobs, &self.mime);
        land(self, &mut jobs).await;
    }

    fn publish(&mut self, publish: impl FnOnce(&mut Folders, &Publishing)) {
        let filter = |name: &FilterName| match name {
            FilterName::Folders => RowFilter::Folders,
            _ => RowFilter::All,
        };
        publish(
            &mut self.folders,
            &Publishing {
                ctx: &self.ctx,
                mime: &self.mime,
                memory: &self.memory,
                filter: &filter,
                arrivals: &self.board,
                special: &self.special,
            },
        );
    }

    fn fresh_build_time(&mut self, path: &Path) -> Duration {
        let view = FolderView {
            order: "name".parse().unwrap(),
            hidden_shown: false,
            filter: FilterName::All,
            path: path.to_path_buf(),
        };
        let started = Instant::now();
        self.publish(|folders, with| {
            folders.open_view(FRESH, view, &mut JoinSet::new(), with.mime);
            folders.publish_folder(path, with);
        });
        let took = started.elapsed();
        self.folders.close(FRESH);
        took
    }

    fn arrive(&mut self, arrival: Arrival) {
        self.board.set(vec![arrival]);
        self.publish(Folders::publish_arrivals);
    }

    fn row(&self, topic: &str, id: &str) -> Value {
        let rows = self.hub.get(topic).unwrap();
        let found = rows.as_array().unwrap().iter().find(|row| row["id"] == id);
        found.cloned().unwrap_or(Value::Null)
    }
}

fn copying_into(folder: &Path, fraction: f64) -> Arrival {
    Arrival {
        folder: folder.to_path_buf(),
        name: "film.mkv".into(),
        job: "7".into(),
        fraction,
        total: 4096,
        merging: false,
    }
}

#[tokio::test]
async fn a_new_fraction_moves_only_the_arriving_row_and_matches_a_full_rebuild() {
    let scratch = Scratch::new("fraction");
    let into = scratch.folder("Into");
    fs::write(into.join("notes.txt"), "kept").unwrap();
    fs::write(into.join(arrivals::part_name("film.mkv", "7")), "part").unwrap();
    let mut shown = Shown::new();
    shown.open(COPYING, &into).await;
    assert_eq!(
        shown.row(COPYING, "film.mkv"),
        Value::Null,
        "hidden until it arrives"
    );

    shown.arrive(copying_into(&into, 0.25));
    let arriving = shown.row(COPYING, "film.mkv");
    assert_eq!(arriving["arriving"]["fraction"], 0.25);
    assert_eq!(arriving["size"], 4096);
    let notes = shown.row(COPYING, "notes.txt");

    shown.arrive(copying_into(&into, 0.5));
    let further = shown.row(COPYING, "film.mkv");
    assert_eq!(further["arriving"]["fraction"], 0.5);
    assert_eq!(further["arriving"]["job"], "7");
    assert_eq!(shown.row(COPYING, "notes.txt"), notes);
    let merged = shown.hub.get(COPYING).unwrap();
    shown.publish(|folders, with| folders.publish_folder(&into, with));
    assert_eq!(shown.hub.get(COPYING).unwrap(), merged);

    shown.board.set(Vec::new());
    shown.publish(Folders::publish_arrivals);
    assert_eq!(shown.row(COPYING, "film.mkv"), Value::Null);
}

#[tokio::test]
async fn copy_ticks_leave_a_big_folder_without_arrivals_alone() {
    let scratch = Scratch::new("ticks");
    let into = scratch.folder("Into");
    fs::write(into.join(arrivals::part_name("film.mkv", "7")), "part").unwrap();
    let big = scratch.folder("Big");
    for number in 0..BIG_FOLDER_ENTRIES {
        fs::write(big.join(format!("file {number}.txt")), "").unwrap();
    }
    let mut shown = Shown::new();
    shown.open(COPYING, &into).await;
    shown.open(BIG, &big).await;
    shown.arrive(copying_into(&into, 0.0));

    let one_rebuild = shown.fresh_build_time(&big);
    let started = Instant::now();
    for tick in 1..=TICKS {
        shown.arrive(copying_into(&into, f64::from(tick) / 100.0));
    }
    let ticks = started.elapsed();
    assert_eq!(shown.row(COPYING, "film.mkv")["arriving"]["fraction"], 0.1);
    assert!(
        ticks < one_rebuild,
        "{TICKS} ticks took {ticks:?}, one rebuild of the big folder {one_rebuild:?}"
    );
}

async fn next_events(folders: &Folders) -> Vec<crate::util::inotify::Event> {
    tokio::time::timeout(Duration::from_secs(5), folders.events())
        .await
        .expect("the folder's watch sends its events")
        .unwrap()
}

async fn land(shown: &mut Shown, jobs: &mut JoinSet<Done>) {
    while land_next(shown, jobs).await {}
}

async fn land_next(shown: &mut Shown, jobs: &mut JoinSet<Done>) -> bool {
    let Some(done) = jobs.join_next().await else {
        return false;
    };
    let done = match done {
        Ok(done) => done,
        Err(lost) => {
            assert!(lost.is_cancelled(), "{lost}");
            return true;
        }
    };
    let landed = match done {
        Done::Part(landed) => shown.folders.part_landed(landed, jobs, &shown.mime),
        Done::Listed {
            path,
            generation,
            listing,
            facts,
        } => shown
            .folders
            .listed(&path, generation, listing, facts)
            .then_some(path),
        Done::Changed {
            path,
            generation,
            entries,
            facts,
        } => shown
            .folders
            .changed(&path, generation, entries, facts)
            .then_some(path),
        Done::NamesLost { path, generation } => {
            shown.folders.names_lost(&path, generation);
            None
        }
        _ => None,
    };
    if let Some(path) = landed {
        shown.publish(|folders, with| folders.publish_folder(&path, with));
    }
    true
}

#[tokio::test]
async fn changes_during_a_read_wait_for_it_and_are_read_after_it_lands() {
    let scratch = Scratch::new("busy");
    let busy = scratch.folder("Busy");
    fs::write(busy.join("first.txt"), "").unwrap();
    let mut shown = Shown::new();
    let view = FolderView {
        order: "name".parse().unwrap(),
        hidden_shown: false,
        filter: FilterName::All,
        path: busy.clone(),
    };
    let mut jobs = JoinSet::new();
    shown
        .folders
        .open_view(COPYING, view, &mut jobs, &shown.mime);
    fs::write(busy.join("late.txt"), "").unwrap();
    let events = next_events(&shown.folders).await;
    shown.folders.note_events(events);
    shown.folders.flush(&mut jobs, &shown.mime);
    assert_eq!(
        jobs.len(),
        1,
        "the running read is neither restarted nor joined"
    );

    land(&mut shown, &mut jobs).await;
    assert!(
        shown.folders.flush_at().is_some(),
        "what changed while reading is read once the read lands"
    );
    shown.folders.flush(&mut jobs, &shown.mime);
    land(&mut shown, &mut jobs).await;
    assert_eq!(shown.row(COPYING, "late.txt")["id"], "late.txt");
    assert_eq!(shown.row(COPYING, "first.txt")["id"], "first.txt");
}

#[tokio::test]
async fn a_name_read_that_panics_keeps_the_listing_and_reads_the_whole_folder_again() {
    let scratch = Scratch::new("names-lost");
    let into = scratch.folder("Into");
    fs::write(into.join("kept.txt"), "").unwrap();
    let mut shown = Shown::new();
    shown.open(COPYING, &into).await;
    fs::write(into.join("new.txt"), "").unwrap();
    let events = next_events(&shown.folders).await;
    shown.folders.note_events(events);
    let mut jobs = JoinSet::new();
    shown.folders.flush(&mut jobs, &shown.mime);
    let Some(Ok(Done::Changed {
        path, generation, ..
    })) = jobs.join_next().await
    else {
        panic!("a name read for new.txt");
    };

    let lost = folders::changed_or_lost(path, generation, |_| panic!("a broken name")).await;
    jobs.spawn(async move { lost });
    land(&mut shown, &mut jobs).await;
    assert_eq!(shown.row(COPYING, "kept.txt")["id"], "kept.txt");
    assert!(shown.folders.flush_at().is_some());

    shown.folders.flush(&mut jobs, &shown.mime);
    land(&mut shown, &mut jobs).await;
    assert_eq!(shown.row(COPYING, "new.txt")["id"], "new.txt");
}

#[tokio::test]
async fn a_folder_read_by_a_helper_is_not_live() {
    let scratch = Scratch::new("helped");
    let Ok(dead) = DeadMount::new(&scratch.0.join("dead")) else {
        return;
    };
    let local = scratch.folder("Local");
    let mut shown = Shown::new();
    let mut jobs = JoinSet::new();
    for (topic, path) in [(COPYING, &dead.path), (BIG, &local)] {
        shown
            .folders
            .open_place(topic, path.clone(), &mut jobs, &shown.mime);
    }
    jobs.abort_all();
    assert!(!shown.folders.live(&dead.path));
    assert!(shown.folders.live(&local));
}

#[tokio::test]
async fn a_watch_refused_on_re_arming_is_a_change_of_the_whole_folder() {
    use std::os::unix::fs::PermissionsExt;
    let scratch = Scratch::new("refused");
    let later = scratch.0.join("Later");
    let mut watches = Watches::default();
    watches.hold(&later);
    assert!(watches.is_live(&later));
    fs::create_dir(&later).unwrap();
    fs::set_permissions(&later, fs::Permissions::from_mode(0o000)).unwrap();
    let events = tokio::time::timeout(Duration::from_secs(5), watches.events())
        .await
        .unwrap()
        .unwrap();
    let changes = watches.changes(events);
    fs::set_permissions(&later, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!watches.is_live(&later));
    assert!(
        changes
            .iter()
            .any(|change| change.path == later && change.name.is_none())
    );
}

const FRESH: &str = "files.test_fuzz_fresh";
const FUZZED_VIEWS: [(&str, &str, bool, &str); 7] = [
    ("files.test_fuzz_0", "name", false, "all"),
    ("files.test_fuzz_1", "name-desc", true, "all"),
    ("files.test_fuzz_2", "modified", true, "folders"),
    ("files.test_fuzz_3", "size-desc", false, "all"),
    ("files.test_fuzz_4", "kind", true, "all"),
    ("files.test_fuzz_5", "modified-desc", false, "all"),
    ("files.test_fuzz_6", "size", true, "folders"),
];
const FUZZ_HOME: &str = "/fuzz-home";
const PLAIN_NAMES: [&str; 17] = [
    "f1", "f2", "f3", "Docs", "b.txt", "B.txt", "c10.txt", "c9.txt", ".hidden", "x.png", "a b",
    "Album", "z", "Z", "ä.txt", ".cache", "film.mkv",
];
const ARRIVING: [(&str, &str, bool); 4] = [
    ("film.mkv", "7", false),
    ("clip.mkv", "8", false),
    ("song.ogg", "7", false),
    ("Album", "9", true),
];

struct Dice(u64);

impl Dice {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % u64::try_from(bound.max(1)).unwrap()).unwrap()
    }

    fn name(&mut self) -> String {
        let parts = ARRIVING.iter().filter(|(.., merging)| !merging).count();
        let at = self.below(PLAIN_NAMES.len() + parts);
        PLAIN_NAMES.get(at).map_or_else(
            || {
                let (name, job, _) = ARRIVING[at - PLAIN_NAMES.len()];
                arrivals::part_name(name, job)
            },
            ToString::to_string,
        )
    }

    fn entry(&mut self, name: &str) -> Entry {
        let kinds = [
            FileKind::Folder,
            FileKind::Text,
            FileKind::Image,
            FileKind::Other,
        ];
        let kind = kinds[self.below(kinds.len())];
        let folder = kind == FileKind::Folder;
        Entry {
            file_name: name.into(),
            name: name.to_string(),
            kind,
            mime: if folder {
                "inode/directory"
            } else {
                "text/plain"
            }
            .to_string(),
            size: (!folder).then(|| u64::try_from(self.below(3)).unwrap()),
            modified: UNIX_EPOCH + Duration::from_secs(u64::try_from(self.below(3)).unwrap()),
            link: false,
            broken: false,
            thumb: None,
            contents: Contents::Other,
        }
    }

    fn arrivals(&mut self, folder: &Path) -> Vec<Arrival> {
        let mut arrivals = Vec::new();
        for (name, job, merging) in ARRIVING {
            if self.below(2) == 0 {
                arrivals.push(Arrival {
                    folder: folder.to_path_buf(),
                    name: name.to_string(),
                    job: job.to_string(),
                    fraction: f64::from(u32::try_from(self.below(4)).unwrap()) / 4.0,
                    total: 4096,
                    merging,
                });
            }
        }
        arrivals
    }
}

fn fuzzed_view(order: &str, hidden_shown: bool, filter: &str) -> FolderView {
    FolderView {
        order: order.parse().unwrap(),
        hidden_shown,
        filter: filter.parse().unwrap(),
        path: PathBuf::from(FUZZ_HOME),
    }
}

impl Shown {
    fn publish_fuzzed(&mut self) {
        let home = Path::new(FUZZ_HOME);
        self.publish(|folders, with| folders.publish_folder(home, with));
    }

    fn change_at_random(&mut self, dice: &mut Dice, listing: &mut Listing) {
        let home = Path::new(FUZZ_HOME);
        let mut changes = Vec::new();
        for _ in 0..=dice.below(4) {
            let name = dice.name();
            let entry = (dice.below(3) > 0).then(|| dice.entry(&name));
            changes.push((OsString::from(name), entry));
        }
        for (name, entry) in &changes {
            match entry {
                Some(entry) => listing.entries.insert(name.clone(), entry.clone()),
                None => listing.entries.remove(name),
            };
        }
        if dice.below(8) == 0 {
            let whole = Listing {
                entries: listing.entries.clone(),
                truncated: false,
            };
            self.folders
                .listed(home, 1, Ok(whole), PlaceFacts::default());
        } else {
            self.folders
                .changed(home, 1, changes, PlaceFacts::default());
        }
    }

    fn assert_views_match_a_fresh_build(&mut self, step: usize) {
        for (topic, order, hidden_shown, filter) in FUZZED_VIEWS {
            let mut jobs = JoinSet::new();
            let view = fuzzed_view(order, hidden_shown, filter);
            self.folders.open_view(FRESH, view, &mut jobs, &self.mime);
            self.publish_fuzzed();
            assert_eq!(
                self.hub.get(topic),
                self.hub.get(FRESH),
                "step {step}: {topic} ({order}, hidden {hidden_shown}, {filter}) drifted from a fresh build"
            );
            self.folders.close(FRESH);
        }
    }
}

#[tokio::test]
async fn edited_views_always_match_a_fresh_build() {
    let home = PathBuf::from(FUZZ_HOME);
    let mut shown = Shown::new();
    shown.special = SpecialDirs::new(
        home.clone(),
        vec![
            ("documents".into(), home.join("f1")),
            ("download".into(), home.join("Docs")),
        ],
    );
    let mut jobs = JoinSet::new();
    for (topic, order, hidden_shown, filter) in FUZZED_VIEWS {
        let view = fuzzed_view(order, hidden_shown, filter);
        shown.folders.open_view(topic, view, &mut jobs, &shown.mime);
    }
    jobs.abort_all();
    let mut dice = Dice(0x9e37_79b9_7f4a_7c15);
    let mut listing = Listing::default();
    shown
        .folders
        .listed(&home, 1, Ok(Listing::default()), PlaceFacts::default());
    shown.publish_fuzzed();
    for step in 0..3_000 {
        shown.change_at_random(&mut dice, &mut listing);
        if dice.below(3) == 0 {
            shown.board.set(dice.arrivals(&home));
            shown.publish(Folders::publish_arrivals);
        }
        shown.publish_fuzzed();
        if dice.below(4) == 0 {
            shown.board.set(dice.arrivals(&home));
            shown.publish(Folders::publish_arrivals);
        }
        shown.assert_views_match_a_fresh_build(step);
    }
}

#[tokio::test]
async fn a_new_file_in_a_big_folder_costs_less_than_rebuilding_it() {
    let scratch = Scratch::new("one-new");
    let big = scratch.folder("Big");
    for number in 0..BIG_FOLDER_ENTRIES {
        fs::write(big.join(format!("file {number}.txt")), "").unwrap();
    }
    let mut shown = Shown::new();
    shown.open(BIG, &big).await;
    let one_rebuild = shown.fresh_build_time(&big);
    let mut jobs = JoinSet::new();
    fs::write(big.join("new.txt"), "x").unwrap();
    let events = next_events(&shown.folders).await;
    shown.folders.note_events(events);
    shown.folders.flush(&mut jobs, &shown.mime);
    let started = Instant::now();
    land(&mut shown, &mut jobs).await;
    let one_new = started.elapsed();
    assert_eq!(shown.row(BIG, "new.txt")["id"], "new.txt");
    assert!(
        one_new * 4 < one_rebuild,
        "one new file took {one_new:?}, one rebuild of the big folder {one_rebuild:?}"
    );
}

#[tokio::test]
async fn an_arriving_copy_shows_after_the_file_of_the_same_name() {
    let home = PathBuf::from(FUZZ_HOME);
    let mut shown = Shown::new();
    let (topic, order, hidden_shown, filter) = FUZZED_VIEWS[0];
    let mut jobs = JoinSet::new();
    shown.folders.open_view(
        topic,
        fuzzed_view(order, hidden_shown, filter),
        &mut jobs,
        &shown.mime,
    );
    jobs.abort_all();
    let part = arrivals::part_name("film.mkv", "7");
    let mut dice = Dice(7);
    let mut listing = Listing::default();
    for name in ["film.mkv", part.as_str()] {
        let mut entry = dice.entry(name);
        entry.kind = FileKind::Other;
        entry.size = Some(1);
        listing.entries.insert(OsString::from(name), entry);
    }
    shown
        .folders
        .listed(&home, 1, Ok(listing), PlaceFacts::default());
    shown.board.set(vec![Arrival {
        folder: home.clone(),
        name: "film.mkv".into(),
        job: "7".into(),
        fraction: 0.5,
        total: 1,
        merging: false,
    }]);
    shown.publish_fuzzed();
    let rows = shown.hub.get(topic).unwrap();
    let arriving: Vec<bool> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|row| !row["arriving"].is_null())
        .collect();
    assert_eq!(arriving, [false, true]);
}

fn named_view(path: &Path) -> FolderView {
    FolderView {
        order: "name".parse().unwrap(),
        hidden_shown: false,
        filter: FilterName::All,
        path: path.to_path_buf(),
    }
}

fn many_files(scratch: &Scratch, name: &str) -> PathBuf {
    let folder = scratch.folder(name);
    for number in 0..STREAMED_ENTRIES {
        fs::write(folder.join(format!("file {number}.txt")), "").unwrap();
    }
    folder
}

#[tokio::test]
async fn a_folder_arrives_in_parts_and_ends_as_a_whole_read_would_show_it() {
    let scratch = Scratch::new("parts");
    let big = many_files(&scratch, "Big");
    let mut shown = Shown::new();
    let mut jobs = JoinSet::new();
    shown
        .folders
        .open_view(BIG, named_view(&big), &mut jobs, &shown.mime);
    shown
        .folders
        .open_place(PLACE, big.clone(), &mut jobs, &shown.mime);
    assert!(land_next(&mut shown, &mut jobs).await);
    let first_rows = shown.hub.get(BIG).unwrap().as_array().unwrap().len();
    assert!(
        first_rows > 0 && first_rows < STREAMED_ENTRIES,
        "{first_rows} rows first"
    );
    assert_eq!(shown.hub.get(PLACE).unwrap()["loading"], true);

    let mut parts = 1;
    while land_next(&mut shown, &mut jobs).await {
        parts += 1;
    }
    assert!(parts > 2, "{parts} parts");
    assert_eq!(shown.hub.get(PLACE).unwrap()["loading"], false);
    assert_eq!(shown.hub.get(PLACE).unwrap()["count"], STREAMED_ENTRIES);
    let streamed = shown.hub.get(BIG).unwrap();
    assert_eq!(streamed.as_array().unwrap().len(), STREAMED_ENTRIES);
    shown
        .folders
        .open_view(FRESH, named_view(&big), &mut jobs, &shown.mime);
    shown.publish(|folders, with| folders.publish_folder(&big, with));
    assert_eq!(shown.hub.get(FRESH).unwrap(), streamed);
}

#[tokio::test]
async fn a_released_folder_reads_no_further_part() {
    let scratch = Scratch::new("released");
    let big = many_files(&scratch, "Big");
    let mut shown = Shown::new();
    let mut jobs = JoinSet::new();
    shown
        .folders
        .open_view(BIG, named_view(&big), &mut jobs, &shown.mime);
    assert!(land_next(&mut shown, &mut jobs).await);
    let first = shown.hub.get(BIG).unwrap();
    assert_eq!(jobs.len(), 1, "the next part is being read");

    shown.folders.close(BIG);
    while let Some(done) = jobs.join_next().await {
        assert!(done.is_err_and(|lost| lost.is_cancelled()));
    }
    assert_eq!(shown.hub.get(BIG).unwrap(), first);
}

#[test]
fn a_stopped_read_reads_no_entry_more() {
    let scratch = Scratch::new("stopped");
    let big = many_files(&scratch, "Big");
    let mime = MimeDb::from_folders(vec![PathBuf::from("/usr/share/mime")]);
    let owner = StopOnDrop::default();
    let first = FolderRead::start(big, owner.flag())
        .unwrap()
        .next_part(&mime);
    assert!(!first.entries.is_empty());
    let rest = first.rest.expect("more than one part");

    drop(owner);
    let after = rest.next_part(&mime);
    assert!(after.entries.is_empty());
    assert!(after.rest.is_some());
}

#[tokio::test]
async fn a_folder_passed_through_quickly_is_never_read() {
    let scratch = Scratch::new("passed");
    let first = scratch.folder("First");
    let passed = scratch.folder("Passed");
    let opened = Inotify::new().unwrap();
    opened.add(&passed, Watch::OPEN).unwrap();
    let read_within = Duration::from_millis(300);
    let mut shown = Shown::new();
    let mut jobs = JoinSet::new();
    shown
        .folders
        .open_view(COPYING, named_view(&first), &mut jobs, &shown.mime);
    shown
        .folders
        .open_view(BIG, named_view(&passed), &mut jobs, &shown.mime);
    tokio::task::yield_now().await;
    shown.folders.close(BIG);
    land(&mut shown, &mut jobs).await;
    let opened_while_passing = tokio::time::timeout(read_within, opened.events()).await;
    assert!(opened_while_passing.is_err(), "the passed folder was read");

    shown
        .folders
        .open_view(BIG, named_view(&passed), &mut jobs, &shown.mime);
    land(&mut shown, &mut jobs).await;
    let opened_when_settled = tokio::time::timeout(read_within, opened.events()).await;
    assert!(
        opened_when_settled.is_ok(),
        "a folder followed alone is read at once"
    );
}

async fn read_then_left(shown: &mut Shown, jobs: &mut JoinSet<Done>, folder: &Path) -> Value {
    shown
        .folders
        .open_view(BIG, named_view(folder), jobs, &shown.mime);
    land(shown, jobs).await;
    shown.folders.close(BIG);
    shown.hub.get(BIG).unwrap()
}

#[tokio::test]
async fn a_folder_gone_back_to_shows_its_rows_before_it_is_read_again() {
    let scratch = Scratch::new("back");
    let big = many_files(&scratch, "Big");
    let mut shown = Shown::new();
    let mut jobs = JoinSet::new();
    let whole = read_then_left(&mut shown, &mut jobs, &big).await;

    shown
        .folders
        .open_view(FRESH, named_view(&big), &mut jobs, &shown.mime);
    shown.publish(|folders, with| folders.publish_folder(&big, with));
    assert_eq!(shown.hub.get(FRESH).unwrap(), whole);
    land(&mut shown, &mut jobs).await;
    assert_eq!(shown.hub.get(FRESH).unwrap(), whole);
}

#[tokio::test]
async fn a_left_folder_is_forgotten_after_a_while() {
    let scratch = Scratch::new("forgotten");
    let big = many_files(&scratch, "Big");
    let mut shown = Shown::new();
    let mut jobs = JoinSet::new();
    read_then_left(&mut shown, &mut jobs, &big).await;
    let forget_at = shown.folders.forget_left_at().expect("the folder is kept");
    assert!(forget_at >= tokio::time::Instant::now() + FORGOTTEN_AFTER - Duration::from_secs(5));

    shown.folders.forget_left_before(forget_at);
    assert!(shown.folders.forget_left_at().is_none());
    shown
        .folders
        .open_view(FRESH, named_view(&big), &mut jobs, &shown.mime);
    assert!(land_next(&mut shown, &mut jobs).await);
    let first_rows = shown.hub.get(FRESH).unwrap().as_array().unwrap().len();
    assert!(first_rows < STREAMED_ENTRIES, "{first_rows} rows first");
}

#[tokio::test]
async fn templates_in_a_folder_also_shown_are_still_watched_once_the_folder_closes() {
    let scratch = Scratch::new("templates-shown");
    let templates = scratch.folder("Templates");
    let mut shown = Shown::new();
    let mut jobs = JoinSet::new();
    shown
        .folders
        .follow_templates(Some(templates.clone()), &mut jobs);
    jobs.join_next().await;
    shown.open(COPYING, &templates).await;
    shown.folders.close(COPYING);

    fs::write(templates.join("Letter.txt"), "").unwrap();
    let events = next_events(&shown.folders).await;
    shown.folders.note_events(events);
    shown.folders.flush(&mut jobs, &shown.mime);
    let Some(Ok(Done::Templates { read, listed })) = jobs.join_next().await else {
        panic!("the templates are read again");
    };
    assert!(shown.folders.templates_read_is_latest(read));
    assert_eq!(listed["templates"][0]["name"], "Letter");
}

#[tokio::test]
async fn a_templates_read_from_before_a_reopen_is_not_the_latest() {
    let scratch = Scratch::new("templates-reopened");
    let templates = scratch.folder("Templates");
    let mut shown = Shown::new();
    let mut jobs = JoinSet::new();
    shown
        .folders
        .follow_templates(Some(templates.clone()), &mut jobs);
    let Some(Ok(Done::Templates { read: early, .. })) = jobs.join_next().await else {
        panic!("the templates are read on follow");
    };
    shown.folders.leave_templates();
    assert!(!shown.folders.templates_read_is_latest(early));
    shown.folders.follow_templates(Some(templates), &mut jobs);
    assert!(!shown.folders.templates_read_is_latest(early));
    shown.folders.leave_templates();
    assert!(shown.folders.is_empty());
}

#[tokio::test]
async fn a_templates_folder_made_after_the_follow_is_read_when_it_appears() {
    let scratch = Scratch::new("templates-later");
    let templates = scratch.0.join("Templates");
    let mut shown = Shown::new();
    let mut jobs = JoinSet::new();
    shown
        .folders
        .follow_templates(Some(templates.clone()), &mut jobs);
    jobs.join_next().await;

    fs::create_dir(&templates).unwrap();
    fs::write(templates.join("Letter.txt"), "").unwrap();
    let events = next_events(&shown.folders).await;
    shown.folders.note_events(events);
    shown.folders.flush(&mut jobs, &shown.mime);
    let Some(Ok(Done::Templates { listed, .. })) = jobs.join_next().await else {
        panic!("the templates are read once their folder appears");
    };
    assert_eq!(listed["templates"][0]["name"], "Letter");
}
