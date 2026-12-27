use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use mars_pacman::{LISTED_BY_A_CHECKOUT, OwnPackages};
use rustix::fs::{StatVfs, StatVfsMountFlags};

use super::telling::seconds_now;
use crate::util::desktop::{AppIndex, data_dirs, languages, path_dirs};
use crate::util::jobs::StopFlag;
use crate::util::shared_walk::{Root as WalkRoot, SharedWalk};
use crate::util::steam::installed::Manifest;

mod app_downloads;
mod counter;
mod finding;
mod fitted;
mod games;
mod in_use;
mod loose;
#[cfg(test)]
pub(super) mod made_up_home;
mod owners;
mod packages;
mod places;
mod plan;
mod projects;
mod relied_on;
mod removable;
mod report;
mod repository;
mod rows;
mod slots;
mod swap;
#[cfg(test)]
mod tests;

use counter::{Counter, InTheOpen};
use finding::Verdict;
use games::Library;
pub(super) use in_use::Running;
use loose::{Loose, LooseFile};
use packages::Installed;
pub(super) use places::Layout;
use places::Look;
use plan::{Part, Plan, SameDisk};
use projects::{Build, Trail};
pub(super) use removable::{Candidate, Removable};
pub(super) use report::{Count, RowCount, Space};
use report::{Item, Report};
pub(super) use rows::{Kind, ROWS, Row};
use slots::Slot;
use swap::SwapFiles;

const TOLD_EVERY: Duration = Duration::from_millis(250);
const LOOK_FOR_PROGRAMS_EVERY: Duration = Duration::from_secs(5);
const THREADS: usize = 4;
const THREADS_WHEN_WAITED_FOR: usize = 16;
const BUSY_PERCENT: f64 = 20.0;
const PRESSURE: &str = "proc/pressure/cpu";
const PACMAN_DB: &str = "var/lib/pacman";
const LOCKED: [(&str, &str); 2] = [("var/lib/docker", "Docker"), (".snapshots", "undo points")];
const ONLY_KNOWN_AT_THE_END: [Row; 6] = [
    Row::AppDownloads,
    Row::OldBuilds,
    Row::Projects,
    Row::Files,
    Row::Installers,
    Row::PartialDownloads,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pace {
    SomebodyWaits,
    LetsOthersGoFirst,
}

struct Facts {
    disk: SameDisk,
    packages: Installed,
    games: Vec<Manifest>,
    swap: SwapFiles,
    app_items: Vec<Item>,
    names: BTreeMap<String, String>,
    folders: BTreeMap<String, String>,
    locked: Vec<String>,
    now: i64,
}

struct Counting<'run> {
    pace: Pace,
    layout: &'run Layout,
    facts: &'run Facts,
    plan: &'run Plan,
    counter: &'run Counter<'run>,
}

#[derive(Default)]
struct Found {
    builds: Vec<(Build, Verdict)>,
    loose: Vec<LooseFile>,
    app_downloads: Option<u64>,
}

pub(super) fn counted(pace: Pace, stop: &StopFlag, tell: impl FnMut(Count)) {
    let threads = match pace {
        Pace::SomebodyWaits => THREADS_WHEN_WAITED_FOR,
        Pace::LetsOthersGoFirst => THREADS,
    };
    count(&Layout::of_this_user(), threads, pace, stop, tell);
}

struct Planned {
    disk: SameDisk,
    games: Vec<Manifest>,
    plan: Plan,
}

fn planned(layout: &Layout) -> Planned {
    let disk = SameDisk::as_home(&layout.root, &layout.home);
    let Library { places, games } = games::library(&layout.data.join("Steam"), &disk);
    let mut places = [places, layout.places()].concat();
    places.extend(layout.places_on(disk.top()));
    let plan = Plan::of(places, &disk);
    Planned { disk, games, plan }
}

fn count(
    layout: &Layout,
    threads: usize,
    pace: Pace,
    stop: &StopFlag,
    mut tell: impl FnMut(Count),
) {
    let Planned { disk, games, plan } = planned(layout);
    let own = OwnPackages::read(
        &layout.root.join(PACMAN_DB),
        &layout.state.join(LISTED_BY_A_CHECKOUT),
    );
    let index = AppIndex::read(&data_dirs(), &languages(), &path_dirs());
    let packages = packages::installed(&layout.root, &layout.root.join(PACMAN_DB), &own);
    let facts = Facts {
        app_items: app_items(&packages, &index),
        packages,
        games,
        swap: swap::swap_files(&layout.root),
        names: names_of_apps(&plan, &index),
        folders: folders_to_open(layout, &disk),
        locked: locked_folders(layout, &disk),
        now: seconds_now(),
        disk,
    };
    let threads = if facts.disk.turns(&layout.root) {
        1
    } else {
        threads
    };
    let counter = Counter::new(&plan.owners, facts.disk.holds_subvolumes(), facts.now);
    let counting = Counting {
        pace,
        layout,
        facts: &facts,
        plan: &plan,
        counter: &counter,
    };
    counting.run(threads, stop, &mut tell);
}

impl Counting<'_> {
    fn run(&self, threads: usize, stop: &StopFlag, tell: &mut impl FnMut(Count)) {
        let mut running = Running::now(&self.layout.root).ok();
        let most_at_once = AtomicUsize::new(self.at_once(threads, running.as_ref()));
        let walk = SharedWalk::new(self.counter, stop, &most_at_once);
        let is_over = AtomicBool::new(false);
        let reporting = thread::current();
        let roots = self.roots();
        thread::scope(|scope| {
            let walking = scope.spawn(|| {
                walk.run(roots, threads);
                is_over.store(true, Ordering::Release);
                reporting.unpark();
            });
            let mut looked_at = Instant::now();
            while !is_over.load(Ordering::Acquire) && !walking.is_finished() {
                tell(self.report(running.as_ref(), &Found::default(), false));
                thread::park_timeout(TOLD_EVERY);
                most_at_once.store(self.at_once(threads, running.as_ref()), Ordering::Relaxed);
                if looked_at.elapsed() > LOOK_FOR_PROGRAMS_EVERY {
                    running = Running::now(&self.layout.root).ok();
                    looked_at = Instant::now();
                }
            }
        });
        if stop.is_set() {
            return;
        }
        self.counter.settle_linked_files();
        let running = Running::with_their_files(&self.layout.root);
        let builds = finding::old_builds(
            self.counter.builds(),
            running.as_ref(),
            self.layout,
            &self.facts.disk,
            self.facts.now,
        );
        let found = Found {
            builds,
            loose: self.counter.loose_files(),
            app_downloads: Some(app_downloads::to_spare(&self.layout.root)),
        };
        let mut count = self.report(running.as_ref(), &found, true);
        count.removable = self.removable(&found);
        tell(count);
    }

    fn at_once(&self, threads: usize, running: Option<&Running>) -> usize {
        let steps_aside = running.is_some_and(Running::has_a_game)
            || self.pace == Pace::LetsOthersGoFirst
                && others_wait_for_the_processor(&self.layout.root);
        if steps_aside { 1 } else { threads }
    }

    fn removable(&self, found: &Found) -> BTreeMap<String, Vec<Removable>> {
        let mut removable: BTreeMap<String, Vec<Removable>> = BTreeMap::new();
        for part in &self.plan.parts {
            if part.slot.row.is_removed_by_storage() {
                let seen = part.folders.iter();
                let seen = seen.filter_map(|folder| Removable::seen(folder, None));
                let row = removable.entry(part.slot.row.id().to_string());
                row.or_default().extend(seen);
            }
        }
        let old = found.builds.iter();
        let old = old.filter(|(_, verdict)| *verdict == Verdict::Old);
        let builds = old.filter_map(|(build, _)| {
            let project = build.project.folder.path();
            Removable::seen(&build.folder.path(), Some(project))
        });
        removable.insert(Row::OldBuilds.id().to_string(), builds.collect());
        removable
    }

    fn roots(&self) -> Vec<WalkRoot<counter::Mark>> {
        let roots = self.plan.roots.iter().map(|root| {
            let open = (root.look != Look::JustCount).then(|| InTheOpen {
                may_be_a_project: root.path != self.layout.home,
                is_downloads: root.look == Look::ForProjectsAndLooseFiles,
                ..InTheOpen::starting_at(Trail::starting_at(&root.path))
            });
            let spot = self.plan.owners.at(&root.path);
            WalkRoot {
                path: root.path.clone(),
                mark: self.counter.root(&root.slot, spot, &root.stat, open),
            }
        });
        roots.collect()
    }

    fn space(&self) -> Space {
        let stats = rustix::fs::statvfs(&self.layout.home).ok();
        let kept_back = |stats: &StatVfs| {
            let blocks = stats.f_bfree.saturating_sub(stats.f_bavail);
            blocks.saturating_mul(stats.f_frsize)
        };
        stats.map_or_else(Space::default, |stats| {
            let disk = crate::util::disk_space::DiskSpace::from(&stats);
            Space {
                total: disk.total,
                used: disk.used(),
                free: disk.free,
                kept_back: if self.facts.disk.keeps_room_back() {
                    kept_back(&stats)
                } else {
                    0
                },
            }
        })
    }

    fn report(&self, running: Option<&Running>, found: &Found, is_done: bool) -> Count {
        let mut report = Report::default();
        for (row, _, _) in ROWS {
            let is_counted = self.counter.is_counted(row) && !ONLY_KNOWN_AT_THE_END.contains(&row);
            if is_counted && row != Row::Rest {
                report.is_counted(row);
            }
        }
        self.add_facts(&mut report);
        self.add_places(&mut report, running, found);
        self.add_games(&mut report);
        add_builds(&mut report, found, never_notes_reads);
        add_loose_files(&mut report, found);
        let mut count = report.finished(self.space(), is_done);
        count.may_free_less = self.facts.disk.holds_subvolumes();
        count.folders.clone_from(&self.facts.folders);
        let rest = count.rows.iter_mut().find(|row| row.id == Row::Rest.id());
        if let Some(rest) = rest {
            rest.names.clone_from(&self.facts.locked);
        }
        count
    }

    fn add_facts(&self, report: &mut Report) {
        if self.facts.disk.has(&self.layout.root.join("usr")) {
            report.add(Row::Mars, self.facts.packages.mars, 0);
            for app in &self.facts.app_items {
                report.add(Row::Apps, app.bytes, 0);
                report.item(Row::Apps, app.clone());
            }
        }
        let here = |file: &&swap::SwapFile| {
            self.facts.disk.has(&file.path) && !file.path.starts_with(&self.layout.home)
        };
        for file in self.facts.swap.used.iter().filter(here) {
            report.add(Row::Swap, file.bytes, 0);
        }
        for file in self.facts.swap.unused.iter().filter(here) {
            let path = file.path.to_string_lossy().into_owned();
            report.add(Row::UnusedSwap, file.bytes, 0);
            report.item(
                Row::UnusedSwap,
                Item {
                    at: Some(file.changed),
                    path: Some(path.clone()),
                    ..named(&path, path.clone(), file.bytes)
                },
            );
        }
    }

    fn slots(&self) -> Vec<Arc<Slot>> {
        let planned = self.plan.parts.iter().map(|part| Arc::clone(&part.slot));
        planned
            .chain(self.counter.slots_made_on_the_way())
            .collect()
    }

    fn add_places(&self, report: &mut Report, running: Option<&Running>, found: &Found) {
        let parts: BTreeMap<_, _> = self
            .plan
            .parts
            .iter()
            .map(|part| (Arc::as_ptr(&part.slot), part))
            .collect();
        for slot in self.slots() {
            let bytes = slot.bytes() + slot.tied();
            let part = parts.get(&Arc::as_ptr(&slot));
            let in_use =
                slot.row.is_safe() && part.is_some_and(|part| self.is_in_use(part, running));
            let may_go = slot.row.is_safe() && !in_use && part.is_some();
            let most = if slot.row == Row::AppDownloads {
                found.app_downloads.unwrap_or(0)
            } else {
                u64::MAX
            };
            let safe = if may_go { slot.bytes().min(most) } else { 0 };
            report.add(slot.row, bytes, safe);
            if in_use && bytes > 0 {
                let holder = app_downloads::held_by(&self.layout.root, running);
                let holder = holder.unwrap_or(app_downloads::PACMAN);
                report.is_used_by(slot.row, slot.item.as_deref().unwrap_or(holder));
            }
            let is_a_game = slot.row == Row::Games;
            if let Some(item) = slot.item.as_deref().filter(|_| !is_a_game) {
                report.item(slot.row, self.item(slot.row, item, bytes));
            }
        }
    }

    fn item(&self, row: Row, item: &str, bytes: u64) -> Item {
        let id = report::item_id(row, item);
        match row {
            Row::AppData => named(&id, self.shown_name(item), bytes),
            Row::Projects => {
                let folder = Path::new(item).file_name().unwrap_or_default();
                named(&id, folder.to_string_lossy().into_owned(), bytes)
            }
            _ => named(&id, item.to_string(), bytes),
        }
    }

    fn is_in_use(&self, part: &Part, running: Option<&Running>) -> bool {
        match part.slot.row {
            Row::Trash => false,
            Row::AppDownloads => app_downloads::held_by(&self.layout.root, running).is_some(),
            _ => running.is_none_or(|running| {
                running.one_of(part.programs)
                    || part.folders.iter().any(|folder| running.holds(folder))
            }),
        }
    }

    fn add_games(&self, report: &mut Report) {
        let is_counted = self.counter.is_counted(Row::Games);
        let mut walked: BTreeMap<String, u64> = BTreeMap::new();
        for slot in self.slots() {
            if let Some(item) = slot.item.as_ref().filter(|_| slot.row == Row::Games) {
                *walked.entry(item.clone()).or_default() += slot.bytes() + slot.tied();
            }
        }
        for game in &self.facts.games {
            let id = games::item_of(&game.app_id);
            let counted = walked.remove(&id).unwrap_or_default();
            let folder = game.folder.as_deref().unwrap_or(Path::new("/"));
            let on_another_drive = !self.facts.disk.has(folder);
            let expected = if is_counted || on_another_drive {
                0
            } else {
                game.bytes.saturating_sub(counted)
            };
            report.add(Row::Games, expected, 0);
            #[expect(clippy::cast_possible_truncation, reason = "a date in whole seconds")]
            let item = Item {
                at: game.last_played.map(|at| at as i64),
                on_another_drive,
                ..named(
                    &id,
                    game.name.clone(),
                    if on_another_drive {
                        game.bytes
                    } else {
                        counted + expected
                    },
                )
            };
            report.item(Row::Games, item);
        }
        for (id, bytes) in walked {
            report.item(Row::Games, named(&id, id.clone(), bytes));
        }
    }

    fn shown_name(&self, identifier: &str) -> String {
        let known = self.facts.names.get(identifier);
        known.map_or_else(|| identifier.to_string(), String::clone)
    }
}

fn folders_to_open(layout: &Layout, disk: &SameDisk) -> BTreeMap<String, String> {
    let mut folders = BTreeMap::new();
    for (row, folder) in layout.folders_to_open() {
        if disk.real_path(folder).is_some() {
            let shown = folder.to_string_lossy().into_owned();
            folders.entry(row.id().to_string()).or_insert(shown);
        }
    }
    folders
}

fn locked_folders(layout: &Layout, disk: &SameDisk) -> Vec<String> {
    let here = LOCKED.iter().filter(|(folder, _)| {
        let folder = layout.root.join(folder);
        folder.is_dir() && disk.has(&folder)
    });
    here.map(|(_, name)| (*name).to_string()).collect()
}

fn app_items(packages: &Installed, index: &AppIndex) -> Vec<Item> {
    let items = packages.apps.iter().map(|(name, bytes)| {
        let shown = index.app_for(name).map(|app| app.name);
        named(name, shown.unwrap_or_else(|| name.clone()), *bytes)
    });
    items.collect()
}

fn names_of_apps(plan: &Plan, index: &AppIndex) -> BTreeMap<String, String> {
    let saved = plan.parts.iter().map(|part| &part.slot);
    let folders = saved
        .filter(|slot| slot.row == Row::AppData)
        .filter_map(|slot| slot.item.clone());
    folders
        .filter_map(|folder| index.app_for(&folder).map(|app| (folder, app.name)))
        .collect()
}

fn named(id: &str, name: String, bytes: u64) -> Item {
    Item {
        id: id.to_string(),
        name,
        bytes,
        ..Item::default()
    }
}

fn add_builds(report: &mut Report, found: &Found, never_notes_reads: impl Fn(&Path) -> bool) {
    for (build, verdict) in &found.builds {
        let bytes = build.slot.bytes() + build.slot.tied();
        report.moves(build.slot.row, build.slot.item.as_deref(), bytes);
        let safe = if *verdict == Verdict::Old {
            build.slot.bytes()
        } else {
            0
        };
        report.add(Row::OldBuilds, bytes, safe);
        if never_notes_reads(&build.folder.path()) {
            report.asks_first(Row::OldBuilds);
        }
        let project = &build.project.folder;
        if *verdict == Verdict::InUse {
            report.is_used_by(Row::OldBuilds, &project.name());
        }
        let id = project.path().to_string_lossy().into_owned();
        report.item(Row::OldBuilds, named(&id, project.name(), bytes));
    }
}

fn add_loose_files(report: &mut Report, found: &Found) {
    for file in &found.loose {
        let path = file.path.to_string_lossy().into_owned();
        let name = file.path.file_name().unwrap_or_default().to_string_lossy();
        let item = Item {
            at: Some(file.changed),
            path: Some(path.clone()),
            ..named(&path, name.into_owned(), file.bytes)
        };
        report.item(Loose::row(file.kind), item);
    }
}

fn never_notes_reads(folder: &Path) -> bool {
    rustix::fs::statvfs(folder).is_ok_and(|facts| facts.f_flag.contains(StatVfsMountFlags::NOATIME))
}

fn others_wait_for_the_processor(root: &Path) -> bool {
    let Ok(pressure) = fs::read_to_string(root.join(PRESSURE)) else {
        return false;
    };
    let ten_seconds = pressure
        .split_whitespace()
        .find_map(|word| word.strip_prefix("avg10="));
    ten_seconds
        .and_then(|percent| percent.parse::<f64>().ok())
        .is_some_and(|percent| percent > BUSY_PERCENT)
}
