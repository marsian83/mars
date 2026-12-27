use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::{self, ErrorKind, Read};
use std::ops::RangeInclusive;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use rustix::fs::{FileType, Mode, OFlags};
use rustix::io::Errno;

use super::plan::SameDisk;
use super::projects::UNTOUCHED_SECONDS;
use crate::util::tree_walk::file_type;

const GIT: &str = ".git";
const POINTER: &str = "gitdir: ";
const LARGEST_TEXT: u64 = 1_000_000;
const LARGEST_INDEX: u64 = 100_000_000;
const CHANGE_WITH_USE: [&str; 3] = ["index", "HEAD", "logs/HEAD"];
const SETTINGS: [&str; 2] = ["config", "config.worktree"];
const MORE_SETTINGS: &str = "[include";
const FILES_ARE_IN: &str = "worktree";
const KIND_OF_NAMES: &str = "objectformat";

const MAGIC: &[u8] = b"DIRC";
const VERSIONS: RangeInclusive<u32> = 2..=4;
const HEADER: usize = 12;
const MODE_AT: usize = 24;
const FLAGS_AT: usize = 60;
const NAME_AT: usize = 62;
const CHECKSUM: usize = 20;
const HAS_MORE_FLAGS: u16 = 0x4000;
const NAME_LENGTH: u16 = 0x0fff;
const KIND: u32 = 0o170_000;
const KINDS_OF_ENTRIES: [u32; 3] = [0o100_000, 0o120_000, 0o160_000];
const NAMES_ARE_ELSEWHERE: [&[u8]; 2] = [b"link", b"sdir"];

pub(super) struct Asked {
    pub(super) folder: PathBuf,
    pub(super) project: PathBuf,
}

struct Repository {
    was_used_lately: bool,
    tracked: HashSet<Vec<u8>>,
}

#[must_use]
pub(super) fn needed(asked: &[Asked], disk: &SameDisk, now: i64) -> Vec<bool> {
    let mut below: BTreeMap<&Path, Vec<usize>> = BTreeMap::new();
    for (at, asked) in asked.iter().enumerate() {
        for above in asked.folder.ancestors().skip(1) {
            below.entry(above).or_default().push(at);
        }
    }
    let mut needed = vec![false; asked.len()];
    for (above, below) in below {
        let inside = |at: usize| {
            let folder = asked[at].folder.strip_prefix(above);
            folder.map_or(Vec::new(), |folder| folder.as_os_str().as_bytes().to_vec())
        };
        let folders: HashSet<Vec<u8>> = below.iter().map(|at| inside(*at)).collect();
        let repository = repository_in(above, &folders, disk, now);
        for at in below {
            needed[at] |= match &repository {
                Ok(None) => false,
                Ok(Some(repository)) => {
                    let is_of_the_project = above.starts_with(&asked[at].project);
                    (repository.was_used_lately && is_of_the_project)
                        || repository.tracked.contains(&inside(at))
                }
                Err(_) => true,
            };
        }
    }
    needed
}

fn unsure() -> io::Error {
    io::Error::from(ErrorKind::InvalidData)
}

fn repository_in(
    above: &Path,
    folders: &HashSet<Vec<u8>>,
    disk: &SameDisk,
    now: i64,
) -> io::Result<Option<Repository>> {
    let Some(git) = git_folder(above, disk)? else {
        return Ok(None);
    };
    read_plain(&git.join("HEAD"), LARGEST_TEXT)?;
    let was_used_lately = CHANGE_WITH_USE
        .iter()
        .any(|file| was_changed_lately(&git.join(file), now));
    let tracked = match read_index(&git.join("index")) {
        Ok(index) => tracked_among(&index, folders).ok_or_else(unsure)?,
        Err(error) if error.kind() == ErrorKind::NotFound => HashSet::new(),
        Err(error) => return Err(error),
    };
    Ok(Some(Repository {
        was_used_lately,
        tracked,
    }))
}

fn git_folder(above: &Path, disk: &SameDisk) -> io::Result<Option<PathBuf>> {
    let git = above.join(GIT);
    let stat = match rustix::fs::lstat(&git) {
        Ok(stat) => stat,
        Err(Errno::NOENT) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let (git, must_have_settings) = match file_type(&stat) {
        FileType::Directory => (git, true),
        FileType::RegularFile => (pointed_at(above, &git, disk)?, false),
        _ => return Err(unsure()),
    };
    for (at, name) in SETTINGS.iter().enumerate() {
        match read_plain(&git.join(name), LARGEST_TEXT) {
            Ok(settings) => {
                if !are_its_files_in(above, &git, &settings, disk) {
                    return Err(unsure());
                }
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {
                if must_have_settings && at == 0 {
                    return Err(error);
                }
            }
            Err(error) => return Err(error),
        }
    }
    Ok(Some(git))
}

fn pointed_at(above: &Path, pointer: &Path, disk: &SameDisk) -> io::Result<PathBuf> {
    let text = read_plain(pointer, LARGEST_TEXT)?;
    let named = text
        .strip_prefix(POINTER.as_bytes())
        .and_then(|rest| str::from_utf8(rest).ok())
        .ok_or_else(unsure)?;
    let git = above.join(named.trim_end_matches('\n'));
    disk.real_path(&git).ok_or_else(unsure)
}

fn are_its_files_in(above: &Path, git: &Path, settings: &[u8], disk: &SameDisk) -> bool {
    let settings = String::from_utf8_lossy(settings);
    settings.lines().all(|line| {
        let line = line.trim_start();
        if line.to_lowercase().starts_with(MORE_SETTINGS) {
            return false;
        }
        let setting = match line
            .strip_prefix('[')
            .and_then(|rest| rest.rsplit_once(']'))
        {
            Some((_, after)) => after,
            None => line,
        };
        let (key, value) = setting.split_once('=').unwrap_or((setting, ""));
        match key.trim().to_lowercase().as_str() {
            FILES_ARE_IN => disk
                .real_path(&git.join(value.trim()))
                .is_some_and(|folder| folder == above),
            KIND_OF_NAMES => false,
            _ => true,
        }
    })
}

fn read_index(path: &Path) -> io::Result<Vec<u8>> {
    let (mut file, length) = open_plain(path, LARGEST_INDEX)?;
    let mut index = vec![0; HEADER];
    file.read_exact(&mut index)?;
    let is_known = index.starts_with(MAGIC)
        && number(&index, 4).is_some_and(|version| VERSIONS.contains(&version));
    if !is_known {
        return Err(unsure());
    }
    file.take(length).read_to_end(&mut index)?;
    Ok(index)
}

fn open_plain(path: &Path, largest: u64) -> io::Result<(File, u64)> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = File::from(rustix::fs::open(path, flags, Mode::empty())?);
    let known = file.metadata()?;
    if !known.is_file() || known.len() > largest {
        return Err(unsure());
    }
    Ok((file, known.len()))
}

fn read_plain(path: &Path, largest: u64) -> io::Result<Vec<u8>> {
    let (file, length) = open_plain(path, largest)?;
    let mut read = Vec::new();
    file.take(length).read_to_end(&mut read)?;
    Ok(read)
}

fn was_changed_lately(file: &Path, now: i64) -> bool {
    rustix::fs::lstat(file).is_ok_and(|stat| now - stat.st_mtime <= UNTOUCHED_SECONDS)
}

fn number(index: &[u8], at: usize) -> Option<u32> {
    let bytes = index.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes(bytes.try_into().ok()?))
}

fn up_to_zero(index: &[u8], at: usize) -> Option<&[u8]> {
    let rest = index.get(at..)?;
    let end = rest.iter().position(|byte| *byte == 0)?;
    Some(&rest[..end])
}

fn dropped_from_the_last_name(index: &[u8], at: &mut usize) -> Option<usize> {
    let mut byte = *index.get(*at)?;
    let mut dropped = usize::from(byte & 0x7f);
    *at += 1;
    while byte & 0x80 != 0 {
        byte = *index.get(*at)?;
        *at += 1;
        let more = dropped.checked_add(1)?.checked_mul(0x80)?;
        dropped = more.checked_add(usize::from(byte & 0x7f))?;
    }
    Some(dropped)
}

fn folders_above(name: &[u8]) -> impl Iterator<Item = &[u8]> {
    let ends = name.iter().enumerate();
    ends.filter(|(_, byte)| **byte == b'/')
        .map(|(at, _)| at)
        .chain([name.len()])
        .map(|end| &name[..end])
}

fn tracked_among(index: &[u8], folders: &HashSet<Vec<u8>>) -> Option<HashSet<Vec<u8>>> {
    let version = number(index, 4)?;
    let mut at = HEADER;
    let mut name = Vec::new();
    let mut found = HashSet::new();
    for _ in 0..number(index, 8)? {
        let kind = number(index, at + MODE_AT)? & KIND;
        let flags = index.get(at + FLAGS_AT..at + NAME_AT)?;
        let flags = u16::from_be_bytes(flags.try_into().ok()?);
        let mut name_at = at + NAME_AT;
        if flags & HAS_MORE_FLAGS != 0 {
            name_at += 2;
        }
        if version == 4 {
            let dropped = dropped_from_the_last_name(index, &mut name_at)?;
            name.truncate(name.len().checked_sub(dropped)?);
        } else {
            name.clear();
        }
        let new_part = up_to_zero(index, name_at)?;
        name.extend_from_slice(new_part);
        let said = usize::from(flags & NAME_LENGTH);
        let is_sound = !name.is_empty()
            && said == name.len().min(usize::from(NAME_LENGTH))
            && KINDS_OF_ENTRIES.contains(&kind);
        if !is_sound {
            return None;
        }
        found.extend(
            folders_above(&name)
                .filter(|folder| folders.contains(*folder))
                .map(<[u8]>::to_vec),
        );
        let end = name_at + new_part.len();
        at = if version == 4 {
            end + 1
        } else {
            at + (end - at + 8) / 8 * 8
        };
    }
    let ends_at = index.len().checked_sub(CHECKSUM)?;
    while at < ends_at {
        if NAMES_ARE_ELSEWHERE.contains(&index.get(at..at + 4)?) {
            return None;
        }
        let length = usize::try_from(number(index, at + 4)?).ok()?;
        at = at.checked_add(8)?.checked_add(length)?;
    }
    (at == ends_at).then_some(found)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::process::Command;

    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("mars-repo-{}-{name}", std::process::id()));
        fs::remove_dir_all(&folder).ok();
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn git(folder: &Path, args: &[&str]) {
        let done = Command::new("git")
            .arg("-C")
            .arg(folder)
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        assert!(done.status.success(), "{args:?} {done:?}");
    }

    fn file(folder: &Path, name: &str) {
        let file = folder.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "text").unwrap();
    }

    fn a_year_from_now() -> i64 {
        super::super::super::telling::seconds_now() + 365 * 24 * 60 * 60
    }

    fn is_needed_at(folder: &Path, project: &Path, now: i64) -> bool {
        let asked = Asked {
            folder: folder.to_path_buf(),
            project: project.to_path_buf(),
        };
        let disk = SameDisk::as_home(Path::new("/"), Path::new("/"));
        needed(&[asked], &disk, now)[0]
    }

    fn is_needed(folder: &Path) -> bool {
        is_needed_at(folder, folder.parent().unwrap(), a_year_from_now())
    }

    #[test]
    fn what_git_tracks_is_read_from_every_kind_of_its_list() {
        for version in ["2", "3", "4"] {
            let root = folder(&format!("version-{version}"));
            git(&root, &["init", "-q"]);
            for name in [
                "src/a",
                "src/long/name/of/a/file",
                "target-of/x",
                "target/debug/app",
            ] {
                file(&root, name);
            }
            git(&root, &["add", "src", "target-of"]);
            if version == "3" {
                git(&root, &["add", "-N", "target/debug/app"]);
                git(&root, &["rm", "-q", "--cached", "target/debug/app"]);
                file(&root, "later");
                git(&root, &["add", "-N", "later"]);
            } else {
                git(&root, &["update-index", "--index-version", version]);
            }
            let index = fs::read(root.join(".git/index")).unwrap();
            assert_eq!(number(&index, 4).unwrap().to_string(), version);
            assert!(!is_needed(&root.join("target")), "{version}");
            assert!(is_needed(&root.join("src")), "{version}");
            git(&root, &["add", "-f", "target/debug/app"]);
            assert!(is_needed(&root.join("target")), "{version}");
            fs::remove_dir_all(&root).unwrap();
        }
    }

    #[test]
    fn the_nearest_repository_is_asked_and_every_one_above_it() {
        let root = folder("nested");
        git(&root, &["init", "-q"]);
        file(&root, "readme");
        git(&root, &["add", "readme"]);
        let inner = root.join("inner");
        file(&inner, "node_modules/lib/index.js");
        assert!(!is_needed(&inner.join("node_modules")));
        git(&inner, &["init", "-q"]);
        git(&inner, &["add", "-f", "node_modules"]);
        assert!(is_needed(&inner.join("node_modules")));
        fs::remove_dir_all(inner.join(".git")).unwrap();
        git(&root, &["add", "-f", "inner/node_modules"]);
        assert!(is_needed(&inner.join("node_modules")));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_repository_used_lately_is_needed_and_so_is_one_kept_elsewhere() {
        let root = folder("lately");
        let kept = folder("lately-kept");
        git(
            &root,
            &["init", "-q", "--separate-git-dir", kept.to_str().unwrap()],
        );
        file(&root, "target/app");
        assert!(root.join(".git").is_file());
        assert!(!is_needed(&root.join("target")));
        let now = super::super::super::telling::seconds_now();
        assert!(is_needed_at(&root.join("target"), &root, now));
        assert!(!is_needed_at(
            &root.join("target"),
            &root.join("inner"),
            now
        ));
        git(&root, &["add", "-f", "target"]);
        assert!(is_needed(&root.join("target")));
        fs::remove_dir_all(&root).unwrap();
        fs::remove_dir_all(&kept).unwrap();
    }

    #[test]
    fn what_cannot_be_read_for_sure_is_needed() {
        let root = folder("unsure");
        git(&root, &["init", "-q"]);
        file(&root, "readme");
        git(&root, &["add", "readme"]);
        let target = root.join("target");
        assert!(!is_needed(&target));
        let (config, index) = (root.join(".git/config"), root.join(".git/index"));
        let sound = fs::read(&index).unwrap();
        for broken in [
            sound[..sound.len() - 1].to_vec(),
            sound[..20].to_vec(),
            [b"JUNK", &sound[4..]].concat(),
            Vec::new(),
        ] {
            fs::write(&index, broken).unwrap();
            assert!(is_needed(&target));
        }
        fs::remove_file(&index).unwrap();
        rustix::fs::mknodat(
            rustix::fs::CWD,
            &index,
            FileType::Fifo,
            Mode::from_raw_mode(0o600),
            0,
        )
        .unwrap();
        assert!(is_needed(&target), "a pipe is never waited for");
        fs::remove_file(&index).unwrap();
        fs::write(&index, &sound).unwrap();
        assert!(!is_needed(&target));
        let was = fs::read_to_string(&config).unwrap();
        for more in [
            "[core]\n\tworktree = ../sub\n",
            "[core] WorkTree=..\\\n/sub\n",
            "[include]\n\tpath = other\n",
            "[includeIf \"gitdir:x\"]\n\tpath = other\n",
            "[extensions]\n\tobjectformat = sha256\n",
        ] {
            fs::write(&config, format!("{was}{more}")).unwrap();
            assert!(is_needed(&target), "{more}");
        }
        for harmless in [
            "[branch \"worktree-x\"]\n\tremote = worktree\n",
            "[core]\n\tworktree = ..\n",
        ] {
            fs::write(&config, format!("{was}{harmless}")).unwrap();
            assert!(!is_needed(&target), "{harmless}");
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_git_folder_elsewhere_that_keeps_its_files_in_another_place_is_needed() {
        let root = folder("elsewhere");
        let kept = folder("elsewhere-kept");
        let arg = kept.to_str().unwrap();
        git(&root, &["init", "-q", "--separate-git-dir", arg]);
        let target = root.join("sub/target");
        file(&root, "sub/target/app");
        assert!(!is_needed(&target));
        let config = kept.join("config");
        let was = fs::read_to_string(&config).unwrap();
        let elsewhere = format!("{was}[core]\n\tworktree = {}\n", root.join("sub").display());
        fs::write(&config, elsewhere).unwrap();
        assert!(is_needed(&target));
        let here = format!("{was}[core]\n\tworktree = {}\n", root.display());
        fs::write(&config, here).unwrap();
        assert!(!is_needed(&target));
        fs::remove_dir_all(&root).unwrap();
        fs::remove_dir_all(&kept).unwrap();
    }
}
