use std::path::PathBuf;

use rustix::fs::Stat;
use serde_json::Value;

use super::access::{self, ALL_BITS, EXECUTE, ItemKind, Level, PEOPLE, READ, WRITE};
use crate::args;
use crate::mailbox::CmdError;
use crate::util::wire_path::path_from_wire;

const SPECIAL_BITS: u32 = 0o7000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Change {
    Whole(u32),
    Access { people: u32, level: Level },
    Runnable(bool),
}

impl Change {
    #[must_use]
    fn applied_to(self, mode: u32, kind: ItemKind) -> u32 {
        match self {
            Change::Whole(whole) => whole,
            Change::Access { people, level } => {
                let (touched, granted) = match kind {
                    ItemKind::Folder => (READ | WRITE | EXECUTE, access::searchable(level.bits())),
                    _ => (READ | WRITE, level.bits()),
                };
                mode & !(touched & people) | granted & people
            }
            Change::Runnable(true) => access::runnable(mode),
            Change::Runnable(false) => mode & !EXECUTE,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Recursive {
    pub files_mode: u32,
    pub folders_mode: u32,
}

impl Recursive {
    #[must_use]
    fn applied_to(self, mode: u32, kind: ItemKind) -> u32 {
        match kind {
            ItemKind::Folder => folder_mode(self.folders_mode),
            _ if mode & EXECUTE != 0 => access::runnable(self.files_mode),
            _ => self.files_mode,
        }
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct Request {
    #[serde(with = "crate::util::wire_path::many")]
    pub paths: Vec<PathBuf>,
    pub change: Option<Change>,
    pub group: Option<u32>,
    pub recursive: Option<Recursive>,
}

impl Request {
    pub(crate) fn parse(request: &Value) -> Result<Request, CmdError> {
        let parsed = Request {
            paths: paths(request)?,
            change: change(request)?,
            group: group(request)?,
            recursive: recursive(request)?,
        };
        if parsed.recursive.is_some() && parsed.change.is_some() {
            return Err(CmdError::bad_request(
                "recursive: replaces mode, set and runnable".to_string(),
            ));
        }
        if parsed.recursive.is_none() && parsed.change.is_none() && parsed.group.is_none() {
            return Err(CmdError::bad_request(
                "nothing to change: give mode, set, group or recursive".to_string(),
            ));
        }
        Ok(parsed)
    }

    #[must_use]
    pub(crate) fn wanted(&self, stat: &Stat) -> u32 {
        let current = stat.st_mode & ALL_BITS;
        let kind = ItemKind::of(stat.st_mode);
        let permissions = match (&self.recursive, &self.change) {
            (Some(modes), _) => modes.applied_to(current, kind),
            (None, Some(change)) => change.applied_to(current, kind),
            (None, None) => current,
        };
        stat.st_mode & SPECIAL_BITS | permissions
    }
}

pub(super) fn paths(request: &Value) -> Result<Vec<PathBuf>, CmdError> {
    let listed = request
        .get("paths")
        .and_then(Value::as_array)
        .filter(|listed| !listed.is_empty())
        .ok_or_else(|| CmdError::bad_request("paths: a list of paths".to_string()))?;
    listed
        .iter()
        .map(|path| {
            path_from_wire(path)
                .filter(|path| path.is_absolute())
                .ok_or_else(|| CmdError::bad_request("paths: absolute paths".to_string()))
        })
        .collect()
}

fn mode(text: &str) -> Result<u32, CmdError> {
    let digits_fit = (3..=4).contains(&text.len());
    let parsed = u32::from_str_radix(text, 8).ok().filter(|_| digits_fit);
    match parsed {
        Some(mode) if mode & SPECIAL_BITS != 0 => Err(CmdError::bad_request(
            "mode: setuid, setgid and sticky are not set or cleared here".to_string(),
        )),
        Some(mode) => Ok(mode),
        None => Err(CmdError::bad_request(
            "mode: three or four octal digits, like 0644".to_string(),
        )),
    }
}

fn change(request: &Value) -> Result<Option<Change>, CmdError> {
    let whole = args::optional_text(request, "mode")?;
    let set = given(request, "set");
    let running = given(request, "runnable");
    match (whole, set, running) {
        (Some(whole), None, None) => Ok(Some(Change::Whole(mode(whole)?))),
        (None, Some(set), None) => access(set).map(Some),
        (None, None, Some(running)) => running
            .as_bool()
            .map(|on| Some(Change::Runnable(on)))
            .ok_or_else(|| CmdError::bad_request("runnable: a bool".to_string())),
        (None, None, None) => Ok(None),
        _ => Err(CmdError::bad_request(
            "mode, set and runnable: one at a time".to_string(),
        )),
    }
}

fn given<'request>(request: &'request Value, key: &str) -> Option<&'request Value> {
    request.get(key).filter(|value| !value.is_null())
}

fn level(levels: &Value, key: &str) -> Result<Level, CmdError> {
    use serde::Deserialize;
    levels
        .get(key)
        .and_then(|level| Level::deserialize(level).ok())
        .ok_or_else(|| CmdError::bad_request(format!("{key}: write, read, write_only or none")))
}

fn access(set: &Value) -> Result<Change, CmdError> {
    let people = match args::text(set, "who")? {
        "all" => ALL_BITS,
        who => PEOPLE
            .into_iter()
            .find_map(|(name, people)| (name == who).then_some(people))
            .ok_or_else(|| CmdError::bad_request("who: owner, group, other or all".to_string()))?,
    };
    Ok(Change::Access {
        people,
        level: level(set, "level")?,
    })
}

fn group(request: &Value) -> Result<Option<u32>, CmdError> {
    match request.get("group") {
        None | Some(Value::Null) => Ok(None),
        Some(gid) => gid
            .as_u64()
            .and_then(|gid| u32::try_from(gid).ok())
            .map(Some)
            .ok_or_else(|| CmdError::bad_request("group: a group id".to_string())),
    }
}

fn recursive(request: &Value) -> Result<Option<Recursive>, CmdError> {
    let Some(levels) = given(request, "recursive") else {
        return Ok(None);
    };
    let files_mode = PEOPLE.into_iter().try_fold(0, |mode, (who, people)| {
        level(levels, who).map(|level| mode | level.bits() & people)
    })?;
    Ok(Some(Recursive {
        files_mode,
        folders_mode: access::searchable(files_mode),
    }))
}

#[must_use]
fn folder_mode(mode: u32) -> u32 {
    [0o700, 0o070, 0o007]
        .into_iter()
        .fold(mode, |kept, triple| {
            let read = triple & READ;
            if mode & read == 0 {
                kept & !(triple & EXECUTE)
            } else {
                kept
            }
        })
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    use serde_json::json;

    use super::*;
    use crate::util::wire_path::wire_path;

    #[expect(clippy::needless_pass_by_value, reason = "tests pass json! literals")]
    fn parse(request: Value) -> Result<Request, CmdError> {
        Request::parse(&request)
    }

    #[test]
    fn a_whole_mode_takes_three_or_four_octal_digits() {
        let parsed = parse(json!({"paths": ["/a"], "mode": "0640"})).unwrap();
        assert_eq!(parsed.change, Some(Change::Whole(0o640)));
        assert!(parse(json!({"paths": ["/a"], "mode": "640"})).is_ok());
        for bad in ["64", "06400", "0689", "rw-"] {
            assert!(
                parse(json!({"paths": ["/a"], "mode": bad})).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn special_bits_are_refused() {
        for special in ["4755", "2755", "1777"] {
            let refused = parse(json!({"paths": ["/a"], "mode": special})).unwrap_err();
            assert_eq!(refused.code, "bad_request", "{special}");
        }
    }

    #[test]
    fn a_path_that_is_not_utf8_keeps_its_exact_bytes() {
        let odd = Path::new(OsStr::from_bytes(b"/a/caf\xe9 50%.txt"));
        let parsed = parse(json!({"paths": [wire_path(odd), "/a/50%25"], "mode": "0644"}));
        assert_eq!(parsed.unwrap().paths, [odd, Path::new("/a/50%25")]);
        assert!(parse(json!({"paths": ["\0a/caf%E9"], "mode": "0644"})).is_err());
    }

    fn changed(request: Value, mode: u32, kind: ItemKind) -> u32 {
        parse(request)
            .unwrap()
            .change
            .unwrap()
            .applied_to(mode, kind)
    }

    #[test]
    fn set_gives_one_class_a_level_and_folders_search_where_they_read() {
        let group_writes = json!({"paths": ["/a"], "set": {"who": "group", "level": "write"}});
        assert_eq!(changed(group_writes.clone(), 0o604, ItemKind::File), 0o664);
        assert_eq!(changed(group_writes, 0o705, ItemKind::Folder), 0o775);
        let others_none = json!({"paths": ["/a"], "set": {"who": "other", "level": "none"}});
        assert_eq!(changed(others_none.clone(), 0o755, ItemKind::File), 0o751);
        assert_eq!(changed(others_none, 0o755, ItemKind::Folder), 0o750);
        let all_read = json!({"paths": ["/a"], "set": {"who": "all", "level": "read"}});
        assert_eq!(changed(all_read, 0o751, ItemKind::File), 0o555);
        assert!(parse(json!({"paths": ["/a"], "set": {"who": "group", "level": "all"}})).is_err());
        assert!(parse(json!({"paths": ["/a"], "set": {"who": "me", "level": "read"}})).is_err());
    }

    #[test]
    fn runnable_follows_reading_and_off_takes_every_execute_bit() {
        let on = json!({"paths": ["/a"], "runnable": true});
        assert_eq!(changed(on, 0o640, ItemKind::File), 0o750);
        let off = json!({"paths": ["/a"], "runnable": false});
        assert_eq!(changed(off, 0o755, ItemKind::File), 0o644);
        assert!(parse(json!({"paths": ["/a"], "runnable": true, "mode": "0644"})).is_err());
        assert!(parse(json!({"paths": ["/a"], "runnable": "yes"})).is_err());
    }

    #[test]
    fn recursive_levels_make_the_files_and_folders_modes() {
        let levels = json!({
            "paths": ["/a"],
            "recursive": {"owner": "write", "group": "read", "other": "none"}
        });
        let recursive = parse(levels).unwrap().recursive.unwrap();
        assert_eq!(recursive.files_mode, 0o640);
        assert_eq!(recursive.folders_mode, 0o750);
        let missing = json!({"paths": ["/a"], "recursive": {"owner": "write", "group": "read"}});
        assert!(parse(missing).is_err());
    }

    #[test]
    fn recursive_replaces_mode_and_something_must_change() {
        let both = json!({
            "paths": ["/a"], "mode": "0644",
            "recursive": {"owner": "write", "group": "read", "other": "read"}
        });
        assert!(parse(both).is_err());
        assert!(parse(json!({"paths": ["/a"]})).is_err());
        assert!(parse(json!({"paths": ["a"], "mode": "0644"})).is_err());
        assert!(parse(json!({"paths": [], "mode": "0644"})).is_err());
    }

    #[test]
    fn folders_keep_execute_only_where_read_is_given() {
        assert_eq!(folder_mode(0o644), 0o644);
        assert_eq!(folder_mode(0o755), 0o755);
        assert_eq!(folder_mode(0o311), 0o200);
        assert_eq!(folder_mode(0o750), 0o750);
        assert_eq!(folder_mode(0o051), 0o050);
    }
}
