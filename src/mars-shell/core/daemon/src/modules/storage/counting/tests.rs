use std::fs;
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

use super::made_up_home::*;
use super::*;

fn row(count: &Count, row: Row) -> &RowCount {
    let found = count.rows.iter().find(|counted| counted.id == row.id());
    found.unwrap_or_else(|| panic!("no row {}", row.id()))
}

fn is_empty(count: &Count, row: Row) -> bool {
    let mut rows = count.rows.iter();
    rows.all(|counted| counted.id != row.id() || counted.bytes == 0)
}

fn megabytes(bytes: u64) -> u64 {
    (bytes + 500_000) / 1_000_000
}

#[test]
fn each_file_is_counted_once_and_by_the_nearest_place() {
    let world = World::new("nearest");
    world.file(".cache/zen/a/page", 4);
    world.file(".cache/other/b", 2);
    world.file("Downloads/thing/b", 5);
    world.file("Videos/film", 7);
    world.file("notes/one", 1);
    symlink(world.home.join("Videos"), world.home.join("notes/link")).unwrap();
    let count = world.counted();
    assert_eq!(megabytes(row(&count, Row::BrowserCaches).bytes), 4);
    assert_eq!(megabytes(row(&count, Row::AppData).bytes), 2);
    assert_eq!(megabytes(row(&count, Row::Downloads).bytes), 5);
    assert_eq!(megabytes(row(&count, Row::Videos).bytes), 7);
    assert_eq!(megabytes(row(&count, Row::Files).bytes), 1);
}

#[test]
fn two_folders_with_one_name_are_added_and_not_doubled() {
    let world = World::new("one-name");
    world.file(".cargo/registry/crate", 2);
    world.file(".cargo/git/checkout", 3);
    let count = world.counted();
    let downloads = row(&count, Row::ProjectDownloads);
    assert_eq!(megabytes(downloads.bytes), 5);
    assert_eq!(megabytes(downloads.safe_bytes), 5);
    let items = &count.inside[Row::ProjectDownloads.id()];
    assert_eq!(items.len(), 1);
    assert_eq!(megabytes(items[0].bytes), 5);
}

#[test]
fn a_download_that_projects_share_is_not_promised_as_free_space() {
    let world = World::new("linked");
    let own = world.file(".bun/install/cache/own", 2);
    fs::hard_link(&own, world.home.join(".bun/install/cache/again")).unwrap();
    let shared = world.file(".bun/install/cache/shared", 3);
    fs::create_dir_all(world.home.join("site")).unwrap();
    fs::hard_link(&shared, world.home.join("site/shared")).unwrap();
    let elsewhere = world.file(".bun/install/cache/elsewhere", 5);
    fs::hard_link(&elsewhere, world.home.join(".root/elsewhere")).unwrap();
    let count = world.counted();
    let downloads = row(&count, Row::ProjectDownloads);
    assert_eq!(megabytes(downloads.safe_bytes), 2);
    assert_eq!(megabytes(row(&count, Row::Files).bytes), 3);
}

#[test]
fn only_a_build_nobody_touched_for_a_month_is_old() {
    let world = World::new("builds");
    world.project("work/old", 40);
    world.project("work/new", 40);
    world.text("work/new/src/lib.rs", "pub fn new() {}");
    let count = world.counted();
    let old = row(&count, Row::OldBuilds);
    assert_eq!((megabytes(old.bytes), megabytes(old.safe_bytes)), (3, 3));
    assert_eq!(count.inside[Row::OldBuilds.id()][0].name, "old");
    assert_eq!(megabytes(row(&count, Row::Projects).bytes), 3);
}

#[test]
fn a_folder_that_only_looks_like_a_build_is_kept() {
    let world = World::new("lookalikes");
    world.project("tracked", 0);
    world.git("tracked", &["add", "-f", "target/debug/app"]);
    world.aged("tracked", 40);
    world.project("untagged", 0);
    world.text("untagged/target/CACHEDIR.TAG", "not the signature");
    world.aged("untagged", 40);
    world.project("no-git", 0);
    fs::remove_dir_all(world.home.join("no-git/.git")).unwrap();
    world.aged("no-git", 40);
    world.text("site/package.json", "{}");
    world.file("site/node_modules/lib/index.js", 2);
    world.git("site", &["init", "-q"]);
    world.project("marked-by-hand", 0);
    fs::rename(
        world.home.join("marked-by-hand/target"),
        world.home.join("marked-by-hand/checkpoints"),
    )
    .unwrap();
    world.aged("marked-by-hand", 40);
    world.project("python", 0);
    world.text("python/.venv/pyvenv.cfg", "home = /usr/bin");
    world.text(
        "python/.venv/CACHEDIR.TAG",
        "Signature: 8a477f597d28d172789f06886806bc55\n",
    );
    world.file("python/.venv/lib/tool.py", 2);
    fs::remove_dir_all(world.home.join("python/target")).unwrap();
    world.aged("python", 40);
    world.text("settings-only/pyproject.toml", "[tool.ruff]");
    world.text("settings-only/.venv/pyvenv.cfg", "home = /usr/bin");
    world.file("settings-only/.venv/lib/tool.py", 2);
    world.git("settings-only", &["init", "-q"]);
    world.text("by-hand/requirements.txt", "torch");
    world.text("by-hand/.venv/pyvenv.cfg", "home = /usr/bin");
    world.file("by-hand/.venv/lib/tool.py", 2);
    world.git("by-hand", &["init", "-q"]);
    world.aged("by-hand", 40);
    world.text("app-data/uv.lock", "");
    world.text("app-data/.venv/pyvenv.cfg", "home = /usr/bin");
    world.file("app-data/.venv/var/app-instance/data.sqlite", 2);
    world.git("app-data", &["init", "-q"]);
    world.aged("app-data", 40);
    world.aged("settings-only", 40);
    world.project("measured", 0);
    world.text("measured/target/criterion/sort/base", "12 ms");
    world.aged("measured", 40);
    world.project("a-kernel", 40);
    let kernel = world.home.join("a-kernel/target/debug/app");
    world.text(
        ".local/share/jupyter/kernels/mine/kernel.json",
        &format!("{{\"argv\": [\"{}\"]}}", kernel.display()),
    );
    world.aged("site", 40);
    let count = world.counted();
    let old = count.inside.get(Row::OldBuilds.id());
    assert_eq!(old, None);
}

#[test]
fn builds_on_a_disk_that_never_notes_reads_are_asked_about() {
    let world = World::new("asks");
    let layout = world.layout();
    for number in 0..10 {
        world.project(&format!("dev/tool-{number}"), 40);
    }
    let Planned { disk, plan, .. } = planned(&layout);
    let counter = Counter::new(&plan.owners, disk.holds_subvolumes(), seconds_now());
    let slot = Arc::new(Slot::new(Row::Projects, None));
    let builds = (0..10).map(|number| {
        let folder = Trail::starting_at(&world.home.join(format!("dev/tool-{number}")));
        let build = Build {
            folder: folder.down_to(c"target"),
            project: projects::Project::in_folder(&folder),
            contents: Arc::default(),
            slot: Arc::new(Slot::of_a_build(number, &slot)),
        };
        build.slot.add(MB as u64);
        (build, Verdict::Old)
    });
    let found = Found {
        builds: builds.collect(),
        loose: counter.loose_files(),
        app_downloads: None,
    };
    for never_notes in [true, false] {
        let mut report = Report::default();
        add_builds(&mut report, &found, |_| never_notes);
        let space = Space {
            total: 100 * MB as u64,
            used: 50 * MB as u64,
            ..Space::default()
        };
        let count = report.finished(space, true);
        assert_eq!(count.asks_first(Row::OldBuilds), never_notes);
        assert_eq!(row(&count, Row::OldBuilds).items, 10);
    }
}

#[test]
fn the_question_names_exactly_the_projects_whose_builds_would_go() {
    let world = World::new("asked-names");
    for number in 0..10 {
        world.project(&format!("dev/tool-{number}"), 40);
    }
    world.project("old/app", 40);
    world.project("older/app", 40);
    world.project("work/app", 0);
    world.text("work/app/Dockerfile", "FROM scratch");
    world.aged("work/app", 40);
    world.project("only", 40);
    world.runs("containerd-shim", None);
    let mut count = world.counted();
    let names = |count: &Count| count.asked_names(Row::OldBuilds, &world.home);
    let mut expected: Vec<String> = (0..10).map(|number| format!("tool-{number}")).collect();
    expected.extend(["only", "~/old/app", "~/older/app"].map(String::from));
    expected.sort();
    assert_eq!(names(&count), expected);
    assert_eq!(count.removable[Row::OldBuilds.id()].len(), expected.len());
    let builds = count.removable.get_mut(Row::OldBuilds.id()).unwrap();
    builds.retain(|build| !build.folder.starts_with(world.home.join("older")));
    assert!(names(&count).contains(&"~/old/app".to_string()));
    assert_eq!(row(&count, Row::OldBuilds).used_by, ["app"]);
}

#[test]
fn a_cache_that_holds_more_than_a_cache_is_never_safe() {
    let world = World::new("more-than-a-cache");
    world.file(".cache/ccache/0/result", 2);
    world.text(".cache/ccache/ccache.conf", "max_size = 20G");
    world.file(".cache/go-build/00/result", 2);
    world.file(".cache/go-build/fuzz/case", 1);
    world.file(".cache/yay/tool/changed-by-hand", 2);
    world.file(".cache/paru/clone/tool/changed-by-hand", 2);
    world.file(".cache/uv/wheels/pack", 2);
    world.text(".zshrc", "export UV_LINK_MODE=symlink");
    let count = world.counted();
    assert_eq!(count.rows.iter().map(|row| row.safe_bytes).sum::<u64>(), 0);
    assert!(count.removable.values().all(Vec::is_empty));
}

#[test]
fn a_build_in_a_project_somebody_works_in_is_in_use() {
    let world = World::new("worked-in");
    world.project("work", 40);
    let mut shell = Command::new("sleep")
        .arg("60")
        .current_dir(world.home.join("work/src"))
        .spawn()
        .unwrap();
    fs::remove_dir(world.home.join(".root/proc")).unwrap();
    symlink("/proc", world.home.join(".root/proc")).unwrap();
    let last = world.counted();
    shell.kill().unwrap();
    shell.wait().unwrap();
    let old = row(&last, Row::OldBuilds);
    assert_eq!((megabytes(old.bytes), old.safe_bytes), (3, 0));
    assert_eq!(old.used_by, ["work"]);
    assert_eq!(last.removable[Row::OldBuilds.id()], []);
}

#[test]
fn a_cache_that_is_a_link_to_somewhere_else_is_never_safe() {
    let world = World::new("a-link");
    world.file("photos/one", 3);
    fs::create_dir_all(world.home.join(".cache")).unwrap();
    symlink(world.home.join("photos"), world.home.join(".cache/zen")).unwrap();
    let count = world.counted();
    assert!(is_empty(&count, Row::BrowserCaches));
    assert_eq!(count.inside[Row::Files.id()][0].name, "photos");
    assert_eq!(megabytes(row(&count, Row::Files).bytes), 3);
}

#[test]
fn a_project_counts_as_used_when_only_its_build_or_its_git_is_new() {
    let world = World::new("used");
    for project in ["old", "built", "committed", "holds-work"] {
        world.project(project, 40);
    }
    world.file("built/target/debug/app", 3);
    world.text("committed/.git/logs/HEAD", "a commit");
    world.text(
        "holds-work/target/src/tool/.git/HEAD",
        "ref: refs/heads/main",
    );
    world.aged("holds-work", 40);
    let count = world.counted();
    let old: Vec<_> = count.inside[Row::OldBuilds.id()]
        .iter()
        .map(|item| item.name.as_str())
        .collect();
    assert_eq!(old, ["old"]);
}

#[test]
fn a_build_that_a_command_or_a_service_runs_is_kept() {
    let world = World::new("relied-on");
    for project in ["dev/tool", "dev/bot", "dev/site", "dev/tools", "dev/linked"] {
        world.project(project, 40);
    }
    fs::create_dir_all(world.home.join(".local/bin")).unwrap();
    symlink(
        world.home.join("dev/tool/target/debug/app"),
        world.home.join(".local/bin/tool"),
    )
    .unwrap();
    world.text(
        ".config/systemd/user/bot.service",
        "[Service]\nExecStart=%h/dev/bot/target/debug/app\n",
    );
    world.text(
        ".root/etc/systemd/system/site.service.d/more.conf",
        "[Service]\nExecStart=/home/alice/dev/site/target/debug/app\n",
    );
    let modules = world.home.join(".nvm/versions/node/v24/lib/node_modules");
    fs::create_dir_all(&modules).unwrap();
    symlink(world.home.join("dev/linked"), modules.join("linked")).unwrap();
    let count = world.counted();
    let old = &count.inside[Row::OldBuilds.id()];
    let names: Vec<_> = old.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(names, ["tools"]);
}

#[test]
fn a_build_that_an_assistants_server_runs_is_kept_whatever_else_its_settings_hold() {
    let world = World::new("relied-on-by-a-server");
    for project in ["dev/my server", "dev/spaced out", "dev/plain", "dev/idle"] {
        world.project(project, 40);
    }
    let run = |folder: &str| format!("{}/target/debug/app", world.home.join(folder).display());
    let settings = serde_json::json!({
        "lastCommand": "ls my\\ tool a\\x20file",
        "mcpServers": {
            "quoted": {"command": "sh", "args": ["-c", run("dev/my\\ server")]},
            "escaped": {"command": run("dev/spaced\\x20out")},
            "plain": {"command": run("dev/plain")},
        },
    });
    world.text(".claude.json", &settings.to_string());
    let count = world.counted();
    let old = &count.inside[Row::OldBuilds.id()];
    let names: Vec<_> = old.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(names, ["idle"]);
}

#[test]
fn a_build_that_is_run_through_linked_settings_is_kept() {
    let world = World::new("linked-settings");
    for project in ["dev/bot", "dev/fish", "dev/scoped", "dev/moved", "dev/site"] {
        world.project(project, 40);
    }
    world.text(
        "dotfiles/bot.service",
        "ExecStart=%h/dev/bot/target/debug/app\n",
    );
    world.text("dotfiles/bin/serve", "exec ~/dev/fish/target/debug/app\n");
    for folder in [
        ".config/systemd/user",
        ".config/fish",
        ".npm-global/lib/node_modules/@alice",
        ".local/bin",
    ] {
        fs::create_dir_all(world.home.join(folder)).unwrap();
    }
    for (target, link) in [
        ("dotfiles/bot.service", ".config/systemd/user/bot.service"),
        ("dotfiles/bin", ".config/fish/functions"),
        ("dev/scoped", ".npm-global/lib/node_modules/@alice/scoped"),
        ("dev/moved", "tools"),
        ("tools/target/debug/app", ".local/bin/moved"),
    ] {
        symlink(world.home.join(target), world.home.join(link)).unwrap();
    }
    let count = world.counted();
    let old = &count.inside[Row::OldBuilds.id()];
    let names: Vec<_> = old.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(names, ["site"]);
}

#[test]
fn a_build_somebody_read_lately_is_kept_and_counting_is_no_reading() {
    let world = World::new("read-lately");
    world.project("run-by-a-timer", 40);
    world.project("forgotten", 40);
    let program = world.home.join("run-by-a-timer/target/debug/app");
    let yesterday = fs::FileTimes::new().set_accessed(SystemTime::now() - DAY);
    fs::File::open(program)
        .unwrap()
        .set_times(yesterday)
        .unwrap();
    for _ in 0..2 {
        let count = world.counted();
        let old = &count.inside[Row::OldBuilds.id()];
        let names: Vec<_> = old.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, ["forgotten"]);
    }
}

#[test]
fn a_home_that_is_a_repository_keeps_only_what_it_tracks() {
    let world = World::new("dotfiles");
    world.project("dev/old", 40);
    world.project("dev/kept", 40);
    fs::remove_dir_all(world.home.join("dev/kept/.git")).unwrap();
    world.git("", &["init", "-q"]);
    world.git("", &["add", "-f", "dev/kept/target/debug/app"]);
    world.git("dev/kept", &["init", "-q"]);
    world.aged("dev/kept", 40);
    let count = world.counted();
    let old = &count.inside[Row::OldBuilds.id()];
    let names: Vec<_> = old.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(names, ["old"]);
}

#[test]
fn a_project_with_a_place_nobody_can_read_is_kept() {
    use std::os::unix::fs::PermissionsExt;
    let world = World::new("locked");
    world.project("locked", 0);
    let locked = world.home.join("locked/data");
    fs::create_dir(&locked).unwrap();
    world.aged("locked", 40);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let count = world.counted();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!count.inside.contains_key(Row::OldBuilds.id()));
}

#[test]
fn what_a_running_program_uses_is_never_safe() {
    let world = World::new("runs");
    world.file(".cache/zen/page", 2);
    world.file(".cache/chromium/page", 3);
    let safe = |world: &World| {
        let count = world.counted();
        let caches = row(&count, Row::BrowserCaches);
        (megabytes(caches.safe_bytes), caches.used_by.clone())
    };
    assert_eq!(safe(&world), (5, vec![]));
    let open_note = world.file("notes/open", 1);
    world.runs("editor", Some(&open_note));
    assert_eq!(
        row(&world.counted(), Row::Files).used_by,
        Vec::<String>::new()
    );
    fs::remove_dir_all(world.home.join(".root/proc/12")).unwrap();
    world.runs("zen", None);
    assert_eq!(safe(&world), (3, vec!["Zen".to_string()]));
    world.runs("something", Some(&world.home.join(".cache/chromium/page")));
    assert_eq!(safe(&world), (2, vec!["Chromium".to_string()]));
    fs::remove_dir_all(world.home.join(".root/proc")).unwrap();
    assert_eq!(safe(&world).0, 0);
}

#[test]
fn a_project_made_for_containers_is_in_use_while_one_runs() {
    let world = World::new("containers");
    world.project("plain", 40);
    world.project("boxed", 0);
    world.text("boxed/Dockerfile", "FROM scratch");
    world.aged("boxed", 40);
    world.runs("containerd-shim", None);
    let count = world.counted();
    let old = row(&count, Row::OldBuilds);
    assert_eq!((megabytes(old.bytes), megabytes(old.safe_bytes)), (6, 3));
    assert_eq!(old.used_by, ["boxed"]);
}

#[test]
fn another_drive_inside_home_is_left_out() {
    let world = World::new("drives");
    let home = world.home.display();
    world.file("films/one", 5);
    world.file("notes/one", 2);
    world.text(
        ".root/proc/self/mountinfo",
        &format!("1 0 8:1 / / rw - ext4 /dev/a rw\n2 1 8:2 / {home}/films rw - ext4 /dev/b rw\n"),
    );
    let count = world.counted();
    assert_eq!(megabytes(row(&count, Row::Files).bytes), 2);
}

#[test]
fn two_projects_with_one_name_stay_two() {
    let world = World::new("same-name");
    world.project("one/web", 0);
    world.project("two/web", 0);
    let count = world.counted();
    let projects = &count.inside[Row::Projects.id()];
    let names: Vec<_> = projects.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(names, ["web", "web"]);
}

#[test]
fn a_shared_download_is_not_called_counted_before_all_its_names_are_seen() {
    let world = World::new("waits");
    let own = world.file(".bun/install/cache/own", 2);
    fs::hard_link(&own, world.home.join(".root/elsewhere")).unwrap();
    let mut told = Vec::new();
    count(
        &world.layout(),
        1,
        Pace::SomebodyWaits,
        &StopFlag::default(),
        |count| {
            told.push(count);
        },
    );
    let (last, early) = told.split_last().unwrap();
    assert!(row(last, Row::ProjectDownloads).is_counted);
    for count in early {
        let found = count
            .rows
            .iter()
            .find(|row| row.id == Row::ProjectDownloads.id());
        assert!(found.is_none_or(|row| !row.is_counted || row.bytes > 0));
    }
}

#[test]
fn old_installers_and_broken_downloads_are_named_and_new_ones_left_alone() {
    let world = World::new("loose");
    world.file("Downloads/system.iso", 2);
    world.file("Downloads/film.part", 3);
    world.aged("Downloads", 10);
    world.file("Downloads/today.iso", 4);
    world.file("Downloads/more/deep.iso", 1);
    let count = world.counted();
    assert_eq!(megabytes(row(&count, Row::Installers).bytes), 2);
    assert_eq!(megabytes(row(&count, Row::PartialDownloads).bytes), 3);
    assert_eq!(megabytes(row(&count, Row::Downloads).bytes), 5);
    let installer = &count.inside[Row::Installers.id()][0];
    assert_eq!(installer.name, "system.iso");
    assert!(installer.at.is_some());
}

#[test]
fn a_game_goes_by_its_name_and_its_saves_are_kept_apart() {
    let world = World::new("games");
    let steam = ".local/share/Steam";
    let library = world.home.join(steam);
    world.text(
        &format!("{steam}/steamapps/libraryfolders.vdf"),
        &format!(
            "\"l\"\n{{\n\"0\"\n{{\n\"path\" \"{}\"\n}}\n}}\n",
            library.display()
        ),
    );
    world.text(
        &format!("{steam}/steamapps/appmanifest_7.acf"),
        "\"AppState\"\n{\n\"appid\" \"7\"\n\"name\" \"Dust Runner\"\n\"installdir\" \"Dust\"\n\"SizeOnDisk\" \"9\"\n}\n",
    );
    world.file(&format!("{steam}/steamapps/common/Dust/data"), 6);
    world.file(&format!("{steam}/steamapps/compatdata/7/save"), 2);
    world.file(&format!("{steam}/steamapps/shadercache/7/cache"), 1);
    let count = world.counted();
    assert_eq!(megabytes(row(&count, Row::Games).bytes), 8);
    assert_eq!(megabytes(row(&count, Row::Shaders).bytes), 1);
    let games: Vec<_> = count.inside[Row::Games.id()]
        .iter()
        .map(|item| (item.name.as_str(), megabytes(item.bytes)))
        .collect();
    assert_eq!(games[..2], [("Dust Runner", 6), ("saves", 2)]);
}

#[test]
fn names_that_are_no_text_and_places_nobody_can_read_do_no_harm() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::PermissionsExt;
    let world = World::new("odd");
    let odd = world.home.join("odd").join(OsStr::from_bytes(b"\xff\xfe"));
    fs::create_dir_all(&odd).unwrap();
    fs::write(odd.join("file"), vec![b'x'; 2 * MB]).unwrap();
    let locked = world.home.join("odd/locked");
    fs::create_dir(&locked).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let count = world.counted();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(megabytes(row(&count, Row::Files).bytes), 2);
}

#[test]
fn the_numbers_agree_with_the_file_system() {
    let world = World::new("agree");
    for number in 0..300 {
        world.text(&format!("stuff/{}/{number}", number % 7), "some text");
    }
    let whole: u64 = walked(&world.home.join("stuff"));
    let count = world.counted();
    assert_eq!(row(&count, Row::Files).bytes, whole + at_home(&world.home));
}

fn at_home(home: &Path) -> u64 {
    fs::symlink_metadata(home).unwrap().blocks() * 512
}

fn walked(path: &Path) -> u64 {
    let own = fs::symlink_metadata(path).unwrap();
    let inside: u64 = if own.is_dir() {
        let entries = fs::read_dir(path).unwrap();
        entries.map(|entry| walked(&entry.unwrap().path())).sum()
    } else {
        0
    };
    own.blocks() * 512 + inside
}

fn a_steam_game(world: &World, library: &str, app_id: u32, name: &str) {
    let steamapps = format!("{library}/steamapps");
    world.text(
        &format!("{steamapps}/appmanifest_{app_id}.acf"),
        &format!(
            "\"AppState\"\n{{\n\"appid\" \"{app_id}\"\n\"name\" \"{name}\"\n\"installdir\" \"{name}\"\n\"SizeOnDisk\" \"9\"\n}}\n"
        ),
    );
    world.file(&format!("{steamapps}/common/{name}/data"), 3);
}

#[test]
fn games_in_a_second_library_count_and_a_library_on_a_missing_drive_does_no_harm() {
    let world = World::new("libraries");
    let steam = ".local/share/Steam";
    let home = world.home.display();
    world.text(
        &format!("{steam}/steamapps/libraryfolders.vdf"),
        &format!(
            "\"l\"\n{{\n\"0\"\n{{\n\"path\" \"{home}/{steam}\"\n}}\n\"1\"\n{{\n\"path\" \"{home}/more-games\"\n}}\n\"2\"\n{{\n\"path\" \"/run/media/alice/gone\"\n}}\n}}\n"
        ),
    );
    a_steam_game(&world, steam, 7, "Dust Runner");
    a_steam_game(&world, "more-games", 8, "Slow Orbit");
    let count = world.counted();
    let mut names: Vec<_> = count.inside[Row::Games.id()]
        .iter()
        .filter(|item| item.id.starts_with("game:"))
        .map(|item| (item.name.as_str(), megabytes(item.bytes)))
        .collect();
    names.sort_unstable();
    assert_eq!(names, [("Dust Runner", 3), ("Slow Orbit", 3)]);
    assert_eq!(megabytes(row(&count, Row::Games).bytes), 6);
}

#[test]
fn an_empty_home_counts_to_the_end() {
    let world = World::new("empty");
    let count = world.counted();
    assert!(count.rows.iter().all(|row| row.is_counted));
    assert_eq!(count.rows.iter().map(|row| row.safe_bytes).sum::<u64>(), 0);
}

#[test]
fn a_folder_that_changes_while_it_is_read_ends_the_count_all_the_same() {
    const FILES: usize = 20_000;
    let world = World::new("changes");
    let folder = world.home.join("busy");
    fs::create_dir_all(&folder).unwrap();
    for number in 0..FILES {
        fs::write(folder.join(number.to_string()), "x").unwrap();
    }
    let files = || {
        (0..FILES)
            .step_by(2)
            .map(|number| folder.join(number.to_string()))
    };
    let count = thread::scope(|scope| {
        scope.spawn(|| {
            for file in files() {
                fs::remove_file(&file).unwrap();
                fs::create_dir_all(file.join("now/a/folder")).unwrap();
            }
        });
        world.counted()
    });
    let at_least = u64::try_from(FILES / 2).unwrap() * 4096;
    assert!(row(&count, Row::Files).bytes >= at_least);
}

#[test]
fn a_row_says_what_is_in_it_and_which_folder_opens() {
    let world = World::new("names");
    world.file("Android/sdk", 5);
    world.file(".rustup/toolchain", 3);
    world.file(".nvm/node", 2);
    world.file(".bun/bin/bun", 1);
    world.file("Videos/film", 1);
    fs::create_dir_all(world.home.join(".root/var/lib/docker")).unwrap();
    let count = world.counted();
    let tools = row(&count, Row::CodingTools);
    assert_eq!(tools.names, ["Android", "Rust", "Node"]);
    assert_eq!(tools.items, 4);
    assert_eq!(row(&count, Row::Rest).names, ["Docker"]);
    let folder = |row: Row| count.folders.get(row.id()).map(PathBuf::from);
    assert_eq!(folder(Row::Videos), Some(world.home.join("Videos")));
    assert_eq!(folder(Row::Files), Some(world.home.clone()));
    assert_eq!(folder(Row::Downloads), None);
}

#[test]
fn a_folder_that_holds_a_folder_of_the_persons_is_never_a_candidate() {
    let world = World::new("holds-films");
    world.file(".cache/yarn/films/film", 1);
    world.file(".cache/pip/pack", 1);
    let layout = Layout {
        user_folders: vec![(Row::Videos, world.home.join(".cache/yarn/films"))],
        ..world.layout()
    };
    let seen = world.counted().removable["project_downloads"].clone();
    assert_eq!(seen.len(), 2);
    let may_go = || -> Vec<String> {
        let candidates = Candidate::worked_out_again(&layout, Row::ProjectDownloads, &seen);
        candidates.into_iter().map(|one| one.name).collect()
    };
    assert_eq!(may_go(), ["pip"]);
    fs::remove_file(world.home.join(".cache/yarn/films/film")).unwrap();
    assert_eq!(
        may_go(),
        ["pip"],
        "an empty folder of the person's stays too"
    );
}
