use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use super::app_downloads::PACMAN;

const LOOKS_WITHIN: Duration = Duration::from_secs(10);
const PYTHON_FOLDER: &[u8] = b"VIRTUAL_ENV=";
const REMOVED: &str = " (deleted)";
const LONGEST_NAME: usize = 15;
const GAME_KEEPER: &str = "reaper";
const GAME_LAUNCH_WORD: &[u8] = b"SteamLaunch";
const RUN_SCRIPTS: [&str; 2] = ["node", "python"];
const CONTAINERS: [&str; 4] = ["containerd-shim", "conmon", "crun", "runc"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in super::super) struct Running {
    own_programs: BTreeSet<String>,
    held: BTreeSet<PathBuf>,
    has_containers: bool,
    has_a_game: bool,
    has_pacman: bool,
}

fn cut(name: &str) -> &str {
    name.get(..LONGEST_NAME).unwrap_or(name)
}

fn launched_a_game(process: &Path) -> bool {
    fs::read(process.join("cmdline")).is_ok_and(|line| {
        line.split(|&byte| byte == 0)
            .any(|word| word == GAME_LAUNCH_WORD)
    })
}

fn script_of(program: &str, process: &Path) -> Option<String> {
    if !RUN_SCRIPTS.iter().any(|runner| program.starts_with(runner)) {
        return None;
    }
    let line = fs::read(process.join("cmdline")).ok()?;
    let mut words = line.split(|&byte| byte == 0).skip(1);
    let script = words.find(|word| !word.is_empty() && !word.starts_with(b"-"))?;
    let script = String::from_utf8_lossy(script);
    let name = Path::new(script.as_ref()).file_stem()?;
    Some(cut(&name.to_string_lossy()).to_string())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Depth {
    Names,
    NamesAndFiles,
}

fn files_of_a_map(map: &str) -> impl Iterator<Item = PathBuf> + '_ {
    map.lines()
        .filter_map(|line| Some(&line[line.find('/')?..]))
        .map(without_the_mark)
}

fn without_the_mark(path: &str) -> PathBuf {
    PathBuf::from(path.strip_suffix(REMOVED).unwrap_or(path))
}

fn within(
    limit: Duration,
    look: impl FnOnce() -> Option<Running> + Send + 'static,
) -> Option<Running> {
    let (tell, told) = mpsc::channel();
    thread::Builder::new()
        .spawn(move || tell.send(look()))
        .ok()?;
    let found = told.recv_timeout(limit);
    if found.is_err() {
        log::info!("storage: looking for programs took too long");
    }
    found.ok().flatten()
}

impl Running {
    pub(in super::super) fn now(root: &Path) -> io::Result<Running> {
        Running::looked_at(root, Depth::Names)
    }

    #[must_use]
    pub(in super::super) fn with_their_files(root: &Path) -> Option<Running> {
        let root = root.to_path_buf();
        within(LOOKS_WITHIN, move || {
            Running::looked_at(&root, Depth::NamesAndFiles).ok()
        })
    }

    fn looked_at(root: &Path, depth: Depth) -> io::Result<Running> {
        let user = rustix::process::getuid().as_raw();
        let mut running = Running::default();
        let itself = std::process::id().to_string();
        for process in fs::read_dir(root.join("proc"))? {
            let process = process?;
            let name = process.file_name();
            let name = name.to_string_lossy();
            if name != itself && name.bytes().all(|byte| byte.is_ascii_digit()) {
                running.look_at(&process.path(), user, depth);
            }
        }
        Ok(running)
    }

    fn look_at(&mut self, process: &Path, user: u32, depth: Depth) {
        let Ok(name) = fs::read(process.join("comm")) else {
            return;
        };
        let name = String::from_utf8_lossy(&name).trim_end().to_string();
        self.has_containers |= CONTAINERS.iter().any(|program| cut(program) == name);
        self.has_pacman |= name == PACMAN;
        if !fs::metadata(process).is_ok_and(|entry| entry.uid() == user) {
            return;
        }
        self.has_a_game |= name == GAME_KEEPER && launched_a_game(process);
        let program = fs::read_link(process.join("exe"))
            .ok()
            .map(|exe| without_the_mark(&exe.to_string_lossy()));
        let file_name = program.as_deref().and_then(Path::file_name);
        if let Some(file_name) = file_name.map(OsStr::to_string_lossy) {
            self.own_programs.extend(script_of(&file_name, process));
            self.own_programs.insert(cut(&file_name).to_string());
        }
        self.own_programs
            .extend(name.split_whitespace().next().map(str::to_string));
        self.own_programs.insert(name);
        if depth == Depth::NamesAndFiles {
            self.held.extend(program);
            self.look_at_files(process);
        }
    }

    fn look_at_files(&mut self, process: &Path) {
        self.held.extend(fs::read_link(process.join("cwd")));
        let line = fs::read(process.join("cmdline")).unwrap_or_default();
        let words = line.split(|&byte| byte == 0);
        self.held.extend(
            words
                .filter(|word| word.starts_with(b"/"))
                .map(|word| PathBuf::from(OsStr::from_bytes(word))),
        );
        let environment = fs::read(process.join("environ")).unwrap_or_default();
        self.held.extend(
            environment
                .split(|&byte| byte == 0)
                .filter_map(|line| line.strip_prefix(PYTHON_FOLDER))
                .map(|folder| PathBuf::from(OsStr::from_bytes(folder))),
        );
        let map = fs::read(process.join("maps")).unwrap_or_default();
        self.held
            .extend(files_of_a_map(&String::from_utf8_lossy(&map)));
        for file in fs::read_dir(process.join("fd"))
            .into_iter()
            .flatten()
            .flatten()
        {
            let target = fs::read_link(file.path());
            self.held
                .extend(target.ok().filter(|path| path.is_absolute()));
        }
    }

    #[must_use]
    pub(in super::super) fn one_of(&self, programs: &[&str]) -> bool {
        programs
            .iter()
            .any(|program| self.own_programs.contains(cut(program)))
    }

    #[must_use]
    pub(in super::super) fn holds(&self, folder: &Path) -> bool {
        self.held
            .range(folder.to_path_buf()..)
            .next()
            .is_some_and(|path| path.starts_with(folder))
    }

    #[must_use]
    pub(in super::super) fn has_containers(&self) -> bool {
        self.has_containers
    }

    #[must_use]
    pub(in super::super) fn has_a_game(&self) -> bool {
        self.has_a_game
    }

    #[must_use]
    pub(super) fn has_pacman(&self) -> bool {
        self.has_pacman
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_that_hangs_is_given_up() {
        let quick = Duration::from_millis(20);
        let hangs = || {
            thread::sleep(Duration::from_secs(2));
            Some(Running::default())
        };
        assert_eq!(within(quick, hangs), None);
        let answers = || Some(Running::default());
        assert_eq!(within(LOOKS_WITHIN, answers), Some(Running::default()));
    }

    #[test]
    fn a_folder_is_held_by_what_lies_in_it_and_not_by_its_neighbours() {
        let running = Running {
            held: ["/p/a-b/x", "/p/a/target/debug/app", "/p/b"]
                .map(PathBuf::from)
                .into(),
            ..Running::default()
        };
        assert!(running.holds(Path::new("/p/a/target")));
        assert!(running.holds(Path::new("/p/a")));
        assert!(running.holds(Path::new("/p/b")));
        assert!(!running.holds(Path::new("/p/a/targ")));
        assert!(!running.holds(Path::new("/p/c")));
    }

    #[test]
    fn a_long_program_name_is_known_as_the_kernel_cuts_it() {
        let running = Running {
            own_programs: BTreeSet::from(["containerd-shim".to_string()]),
            ..Running::default()
        };
        assert!(running.one_of(&["containerd-shim-runc-v2"]));
        assert!(!running.one_of(&["containerd"]));
    }

    #[test]
    fn a_program_with_another_title_is_known_by_its_file_and_its_first_word() {
        let root = std::env::temp_dir().join(format!("mars-titles-{}", std::process::id()));
        for (process, title, program) in [
            ("12", "MainThread", "/usr/bin/node"),
            ("13", "npm exec @tool", "/opt/tools/runner (deleted)"),
        ] {
            let process = root.join("proc").join(process);
            fs::create_dir_all(&process).unwrap();
            fs::write(process.join("comm"), format!("{title}\n")).unwrap();
            std::os::unix::fs::symlink(program, process.join("exe")).unwrap();
        }
        let line = "node\0--no-warnings\0/opt/pnpm/bin/pnpm.cjs\0install\0";
        fs::write(root.join("proc/12/cmdline"), line).unwrap();
        let running = Running::now(&root).unwrap();
        for program in ["node", "pnpm", "npm", "runner"] {
            assert!(running.one_of(&[program]), "{program}");
        }
        assert!(!running.one_of(&["tool", "install"]));
        let running = Running::with_their_files(&root).unwrap();
        assert!(running.holds(Path::new("/opt/pnpm")));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn what_a_program_has_mapped_is_held() {
        let map = "7f00-7f01 r-xp 00000000 fe:01 123    /p/a dir/lib.so\n7f02-7f03 rw-p 00000000 00:00 0\n7f04-7f05 r--p 0 fe:01 9 /p/old.so (deleted)\n";
        let files: Vec<_> = files_of_a_map(map).collect();
        assert_eq!(files, ["/p/a dir/lib.so", "/p/old.so"].map(PathBuf::from));
    }

    #[test]
    fn a_game_is_known_by_what_steam_keeps_beside_it() {
        let root = std::env::temp_dir().join(format!("mars-game-{}", std::process::id()));
        let process = root.join("proc/12");
        fs::create_dir_all(&process).unwrap();
        fs::write(process.join("comm"), "reaper\n").unwrap();
        fs::write(
            process.join("cmdline"),
            "reaper\0SteamLaunch\0AppId=1\0--\0game",
        )
        .unwrap();
        assert!(Running::now(&root).unwrap().has_a_game());
        fs::write(process.join("cmdline"), "reaper\0--old").unwrap();
        assert!(!Running::now(&root).unwrap().has_a_game());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_real_program_holds_the_folder_it_works_in_and_this_one_never_counts() {
        let folder = std::env::temp_dir().join(format!("mars-holds-{}", std::process::id()));
        for inside in ["theirs", "ours"] {
            fs::create_dir_all(folder.join(inside)).unwrap();
        }
        let folder = fs::canonicalize(folder).unwrap();
        let _ours = fs::File::open(folder.join("ours")).unwrap();
        let mut program = std::process::Command::new("sleep")
            .arg("60")
            .current_dir(folder.join("theirs"))
            .spawn()
            .unwrap();
        let running = Running::with_their_files(Path::new("/")).unwrap();
        program.kill().unwrap();
        program.wait().unwrap();
        fs::remove_dir_all(&folder).unwrap();
        assert!(running.holds(&folder.join("theirs")));
        assert!(!running.holds(&folder.join("ours")));
    }
}
