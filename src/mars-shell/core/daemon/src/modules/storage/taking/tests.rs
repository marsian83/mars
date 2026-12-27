use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;

use super::*;
use crate::modules::storage::counting::made_up_home::World;

const YARN: &str = ".cache/yarn";

fn record_of(world: &World) -> PathBuf {
    world.home.join(".local/state/set-aside.json")
}

fn seen(world: &World, row: Row) -> Vec<Removable> {
    world.counted().removable[row.id()].clone()
}

fn taken_while(world: &World, row: Row, in_between: impl FnOnce()) -> Taken {
    let (layout, record, seen) = (world.layout(), record_of(world), seen(world, row));
    let mut removal = Removal::begun(&layout, &record, row, &seen);
    let next = removal.next_set_aside().unwrap();
    in_between();
    removal.finish(next);
    removal.taken
}

fn cut_off(world: &World, row: Row) {
    let (layout, record, seen) = (world.layout(), record_of(world), seen(world, row));
    let mut removal = Removal::begun(&layout, &record, row, &seen);
    assert!(removal.next_set_aside().is_some());
}

fn all_passed_over(how_many: usize) -> Taken {
    Taken {
        passed_over: how_many,
        ..Taken::default()
    }
}

fn taken(world: &World, row: Row, seen: &[Removable]) -> Taken {
    removed(&world.layout(), &record_of(world), row, seen)
}

fn names_in(folder: PathBuf) -> Vec<String> {
    let names = fs::read_dir(folder).unwrap();
    let mut names: Vec<_> = names
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn an_old_build_goes_and_everything_else_stays() {
    let world = World::new("take-build");
    world.project("dev/old", 40);
    world.project("dev/new", 3);
    let seen = seen(&world, Row::OldBuilds);
    let taken = taken(&world, Row::OldBuilds, &seen);
    assert_eq!(taken.removed, 1);
    assert!(taken.left.is_nothing());
    assert_eq!(
        names_in(world.home.join("dev/old")),
        [".git", "Cargo.toml", "src"]
    );
    assert!(world.home.join("dev/new/target/debug/app").exists());
    assert!(Record::read(&record_of(&world)).is_empty());
}

#[test]
fn a_project_somebody_opened_after_the_count_keeps_its_build() {
    let world = World::new("take-touched");
    world.project("dev/old", 40);
    let seen = seen(&world, Row::OldBuilds);
    world.text("dev/old/src/main.rs", "fn main() { work() }");
    let taken = taken(&world, Row::OldBuilds, &seen);
    assert_eq!(taken, all_passed_over(1));
    assert!(!taken.took_everything());
    assert!(world.home.join("dev/old/target/debug/app").exists());
}

#[test]
fn a_folder_that_isnt_the_one_counted_stays() {
    let world = World::new("take-replaced");
    world.file(".cache/yarn/v6/pack", 1);
    world.file(".cache/pip/http/pack", 1);
    world.file("Videos/film", 1);
    let seen = seen(&world, Row::ProjectDownloads);
    fs::rename(world.home.join(YARN), world.home.join(".cache/kept")).unwrap();
    world.file(".cache/yarn/v6/new", 1);
    fs::rename(
        world.home.join(".cache/pip"),
        world.home.join(".cache/kept-too"),
    )
    .unwrap();
    symlink(world.home.join("Videos"), world.home.join(".cache/pip")).unwrap();
    let taken = taken(&world, Row::ProjectDownloads, &seen);
    assert_eq!(taken, all_passed_over(2));
    for kept in [
        ".cache/yarn/v6/new",
        ".cache/kept/v6/pack",
        ".cache/kept-too/http/pack",
        "Videos/film",
    ] {
        assert!(world.home.join(kept).exists(), "{kept}");
    }
}

#[test]
fn links_go_and_what_they_lead_to_stays() {
    let world = World::new("take-links");
    world.file(".cache/yarn/v6/pack", 1);
    world.file("Videos/film", 1);
    symlink(world.home.join("Videos"), world.home.join(YARN).join("all")).unwrap();
    symlink(
        world.home.join("Videos/film"),
        world.home.join(YARN).join("v6/film"),
    )
    .unwrap();
    let seen = seen(&world, Row::ProjectDownloads);
    assert_eq!(taken(&world, Row::ProjectDownloads, &seen).removed, 1);
    assert_eq!(names_in(world.home.join(".cache")), [""; 0]);
    assert!(world.home.join("Videos/film").exists());
}

#[test]
fn read_only_folders_go_too() {
    let world = World::new("take-locked");
    world.file("go/pkg/mod/tool/code", 1);
    let locked = world.home.join("go/pkg/mod/tool");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
    let seen = seen(&world, Row::ProjectDownloads);
    let taken = taken(&world, Row::ProjectDownloads, &seen);
    assert!(taken.left.is_nothing(), "{taken:?}");
    assert!(!world.home.join("go/pkg/mod").exists());
}

#[test]
fn a_program_that_runs_keeps_its_part() {
    let world = World::new("take-running");
    world.file(".cache/yarn/v6/pack", 1);
    world.file(".cache/pip/http/pack", 1);
    let seen = seen(&world, Row::ProjectDownloads);
    world.runs("yarn", None);
    let taken = taken(&world, Row::ProjectDownloads, &seen);
    assert_eq!(
        (taken.removed, taken.used_by),
        (1, vec!["Yarn".to_string()])
    );
    assert_eq!(names_in(world.home.join(".cache")), ["yarn"]);
}

#[test]
fn what_the_remover_has_open_itself_is_no_use() {
    let world = World::new("take-itself");
    world.file(".cache/yarn/v6/pack", 1);
    let itself = std::process::id().to_string();
    symlink("/proc/self", world.home.join(".root/proc").join(itself)).unwrap();
    let seen = seen(&world, Row::ProjectDownloads);
    assert_eq!(taken(&world, Row::ProjectDownloads, &seen).removed, 1);
    assert!(!world.home.join(YARN).exists());
}

#[test]
fn a_program_that_starts_in_between_gets_its_folder_back() {
    let world = World::new("take-started");
    world.file(".cache/yarn/v6/pack", 1);
    let taken = taken_while(&world, Row::ProjectDownloads, || {
        assert!(!world.home.join(YARN).exists());
        world.runs("yarn", None);
    });
    assert_eq!((taken.removed, taken.used_by.len()), (0, 1));
    assert!(world.home.join(".cache/yarn/v6/pack").exists());
    assert!(Record::read(&record_of(&world)).is_empty());
}

#[test]
fn a_fresh_folder_a_program_made_in_between_is_never_touched() {
    let world = World::new("take-fresh");
    world.file(".cache/yarn/v6/pack", 1);
    let taken = taken_while(&world, Row::ProjectDownloads, || {
        world.file(".cache/yarn/v6/fresh", 1);
        world.runs("yarn", None);
    });
    assert_eq!(taken.removed, 1);
    assert_eq!(names_in(world.home.join(".cache")), ["yarn"]);
    assert_eq!(names_in(world.home.join(".cache/yarn/v6")), ["fresh"]);
}

#[test]
fn what_a_power_cut_left_goes_next_time_and_what_only_looks_like_it_stays() {
    let world = World::new("take-power-cut");
    world.file(".cache/yarn/v6/pack", 1);
    world.file(".cache/.mars-removing-1/letter", 1);
    cut_off(&world, Row::ProjectDownloads);
    assert_eq!(names_in(world.home.join(".cache")).len(), 2);
    taken(&world, Row::Shaders, &[]);
    assert_eq!(names_in(world.home.join(".cache")), [".mars-removing-1"]);
    assert!(Record::read(&record_of(&world)).is_empty());
}

#[test]
fn a_restart_that_numbers_the_disk_anew_changes_nothing() {
    let world = World::new("take-renumbered");
    world.file(".cache/yarn/v6/pack", 1);
    cut_off(&world, Row::ProjectDownloads);
    let mut places = Record::read(&record_of(&world));
    places[0].item.device += 1;
    Record::write(&record_of(&world), places).unwrap();
    taken(&world, Row::Shaders, &[]);
    assert_eq!(names_in(world.home.join(".cache")), [""; 0]);
}

#[test]
fn what_was_left_stays_while_a_program_has_it_open() {
    let world = World::new("take-left-open");
    world.file(".cache/yarn/v6/pack", 1);
    cut_off(&world, Row::ProjectDownloads);
    let left = Record::read(&record_of(&world))[0].folder_aside();
    world.runs("editor", Some(&left.join("v6/pack")));
    taken(&world, Row::Shaders, &[]);
    assert!(left.join("v6/pack").exists());
    assert_eq!(Record::read(&record_of(&world)).len(), 1);
}

#[test]
fn only_one_folder_is_out_of_its_place_at_a_time() {
    let world = World::new("take-one-by-one");
    for folder in ["yarn", "pip", "pnpm"] {
        world.file(&format!(".cache/{folder}/pack"), 1);
    }
    cut_off(&world, Row::ProjectDownloads);
    let names = names_in(world.home.join(".cache"));
    let aside = names.iter().filter(|name| name.starts_with(ASIDE)).count();
    assert_eq!((names.len(), aside), (3, 1));
}

#[test]
fn a_record_of_something_that_never_moved_is_dropped() {
    let world = World::new("take-unmoved");
    let pack = world.file(".cache/yarn/v6/pack", 1);
    cut_off(&world, Row::ProjectDownloads);
    let place = Record::read(&record_of(&world)).remove(0);
    fs::rename(place.folder_aside(), world.home.join(YARN)).unwrap();
    assert_eq!(Record::read(&record_of(&world)).len(), 1);
    taken(&world, Row::Shaders, &[]);
    assert!(pack.exists());
    assert!(Record::read(&record_of(&world)).is_empty());
}

#[test]
fn without_a_record_a_folder_is_emptied_where_it_is() {
    let world = World::new("take-full-disk");
    world.file(".cache/yarn/v6/pack", 1);
    world.file(".cache/pip/http/pack", 1);
    let seen = seen(&world, Row::ProjectDownloads);
    world.text(".local/state", "a file in the way");
    let taken = taken(&world, Row::ProjectDownloads, &seen);
    assert_eq!(taken.removed, 2);
    assert_eq!(names_in(world.home.join(".cache")), [""; 0]);
}

#[test]
fn without_a_record_a_program_that_starts_in_between_keeps_its_folder_too() {
    let world = World::new("take-full-disk-started");
    world.file(".cache/yarn/v6/pack", 1);
    world.text(".local/state", "a file in the way");
    let taken = taken_while(&world, Row::ProjectDownloads, || {
        assert!(world.home.join(YARN).exists());
        world.runs("yarn", None);
    });
    assert_eq!((taken.removed, taken.used_by.len()), (0, 1));
    assert!(world.home.join(".cache/yarn/v6/pack").exists());
}

#[test]
fn rows_that_something_else_removes_are_left_alone() {
    let world = World::new("take-trash");
    let thrown = world.file(".local/share/Trash/files/letter", 1);
    assert!(!world.counted().removable.contains_key("trash"));
    let trash = Removable::seen(&world.home.join(".local/share/Trash"), None).unwrap();
    assert_eq!(taken(&world, Row::Trash, &[trash]), all_passed_over(1));
    assert!(thrown.exists());
}
