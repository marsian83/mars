use std::collections::BTreeSet;
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;

use regex::Regex;

use super::error::VpnError;
use super::lookups;
use super::model::{self, Paths};
use super::root_helper;
use super::work_dir::WorkDir;

use crate::util::xdg;

const CONFIG_LIMIT_BYTES: u64 = 64 * 1024;
const CONFIG_SEPARATOR: &str = "\0";
const NAME_LENGTH: usize = 15;
const NAME_STEM_LENGTH_WHEN_TAKEN: usize = 12;
const ZIP_MAGIC: [&[u8]; 2] = [b"PK\x03\x04", b"PK\x05\x06"];

static PROVIDER_PREFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(protonvpn|proton|pvpn|mullvad)[-_ #]*").expect("a valid pattern")
});
static NOT_IN_NAMES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[^a-z0-9_=+.-]+").expect("a valid pattern"));
static DASHES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"-{2,}").expect("a valid pattern"));

#[derive(Clone, Copy, PartialEq, Eq)]
enum Unusable {
    NotWireGuard,
    NotText,
    TooBig,
}

impl Unusable {
    const ALL: [Unusable; 3] = [Unusable::NotWireGuard, Unusable::NotText, Unusable::TooBig];

    fn counted(self, count: usize) -> String {
        match self {
            Unusable::NotWireGuard => format!("{count} that weren't WireGuard configs"),
            Unusable::NotText => format!("{count} that weren't plain text"),
            Unusable::TooBig => format!("{count} over {} KiB", CONFIG_LIMIT_BYTES / 1024),
        }
    }
}

type Skipped = Vec<(String, Unusable)>;

pub(super) struct Imported {
    pub names: Vec<String>,
    skipped: Skipped,
}

impl Imported {
    pub(super) fn skipped_text(&self) -> Option<String> {
        (!self.skipped.is_empty()).then(|| skipped_summary(&self.skipped))
    }
}

fn skipped_summary(skipped: &[(String, Unusable)]) -> String {
    let counts: Vec<String> = Unusable::ALL
        .into_iter()
        .filter_map(|kind| {
            let count = skipped.iter().filter(|(_, why)| *why == kind).count();
            (count > 0).then(|| kind.counted(count))
        })
        .collect();
    format!("Skipped {}", counts.join(", "))
}

fn nothing_added(skipped: &[(String, Unusable)]) -> String {
    if skipped.is_empty() {
        return "Nothing to add".into();
    }
    if skipped
        .iter()
        .all(|(_, why)| *why == Unusable::NotWireGuard)
    {
        let files: Vec<&str> = skipped.iter().map(|(file, _)| file.as_str()).collect();
        return format!("No WireGuard configs in {}", files.join(", "));
    }
    skipped_summary(skipped)
}

fn trim_dashes_and_dots(s: &str) -> &str {
    s.trim_matches(['-', '.'])
}

#[must_use]
pub(super) fn profile_name(stem: &str, taken: &BTreeSet<String>) -> String {
    let lower = stem.to_lowercase();
    let unprefixed = PROVIDER_PREFIX.replace(&lower, "");
    let dashed = NOT_IN_NAMES.replace_all(&unprefixed, "-");
    let single = DASHES.replace_all(&dashed, "-");
    let cut: String = trim_dashes_and_dots(&single)
        .chars()
        .take(NAME_LENGTH)
        .collect();
    let base = match trim_dashes_and_dots(&cut) {
        "" => "vpn".to_string(),
        name => name.to_string(),
    };
    let mut name = base.clone();
    let mut number = 2;
    while taken.contains(&name) {
        let suffix = format!("-{number}");
        let stem_length = NAME_STEM_LENGTH_WHEN_TAKEN.min(NAME_LENGTH - suffix.len());
        let stem: String = base.chars().take(stem_length).collect();
        name = format!("{}{suffix}", stem.trim_end_matches(['-', '.']));
        number += 1;
    }
    name
}

fn is_zip(path: &Path) -> bool {
    let mut head = [0u8; 4];
    fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok_and(|()| ZIP_MAGIC.contains(&head.as_slice()))
}

fn configs_under(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(listing) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = listing.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            configs_under(&path, found);
        } else if path.extension().is_some_and(|e| e == "conf") {
            found.push(path);
        }
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn unpack(chosen: &[PathBuf], into: &Path) -> (Vec<PathBuf>, Skipped) {
    let mut configs = Vec::new();
    let mut skipped = Vec::new();
    for (number, path) in chosen.iter().enumerate() {
        if is_zip(path) {
            let dir = into.join(format!("{number:04}"));
            let unzipped = fs::create_dir_all(&dir).is_ok()
                && Command::new("bsdtar")
                    .arg("-xf")
                    .arg(path)
                    .arg("-C")
                    .arg(&dir)
                    .arg("*.conf")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .is_ok();
            if unzipped {
                configs_under(&dir, &mut configs);
            }
        } else if path.extension().is_some_and(|e| e == "conf") && path.is_file() {
            configs.push(path.clone());
        } else {
            skipped.push((file_name(path), Unusable::NotWireGuard));
        }
    }
    (configs, skipped)
}

pub(super) fn import(paths: &Paths, chosen: &[PathBuf]) -> Result<Imported, VpnError> {
    root_helper::installed(paths)?;
    let work = WorkDir::new("import")?;
    let imported = import_through_helper(paths, chosen, work.path())?;
    drop(work);
    if imported.names.iter().any(|n| model::is_mullvad_name(n))
        && let Err(e) = lookups::fetch_places(paths)
    {
        log::info!("vpn: Mullvad's places: {e}");
    }
    Ok(imported)
}

fn import_through_helper(
    paths: &Paths,
    chosen: &[PathBuf],
    work: &Path,
) -> Result<Imported, VpnError> {
    let (configs, mut skipped) = unpack(chosen, work);
    let mut names = Vec::new();
    let mut taken = BTreeSet::new();
    let mut args = vec!["import".to_string()];
    let mut texts = Vec::new();
    for config in configs {
        let text = match read_config(&config) {
            Ok(text) => text,
            Err(why) => {
                skipped.push((file_name(&config), why));
                continue;
            }
        };
        let stem = config
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let name = profile_name(&stem, &taken);
        taken.insert(name.clone());
        args.push(name.clone());
        texts.push(text);
        names.push(name);
    }
    if names.is_empty() {
        return Err(VpnError::Refused(nothing_added(&skipped)));
    }
    let sent = texts.join(CONFIG_SEPARATOR);
    root_helper::run(paths, &args, sent.as_bytes(), root_helper::ADDING_FAILED)?;
    Ok(Imported { names, skipped })
}

fn read_config(path: &Path) -> Result<String, Unusable> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(CONFIG_LIMIT_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|_| Unusable::NotWireGuard)?;
    if !u64::try_from(bytes.len()).is_ok_and(|length| length <= CONFIG_LIMIT_BYTES) {
        return Err(Unusable::TooBig);
    }
    let text = String::from_utf8(bytes).map_err(|_| Unusable::NotText)?;
    if text.contains(CONFIG_SEPARATOR) {
        return Err(Unusable::NotText);
    }
    if !text.contains("[Interface]") || !text.contains("[Peer]") {
        return Err(Unusable::NotWireGuard);
    }
    Ok(text)
}

#[must_use]
pub(super) fn downloads_folder() -> Option<PathBuf> {
    xdg::user_dir_named("DOWNLOAD").filter(|folder| folder.is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(stem: &str, taken: &[&str]) -> String {
        let taken = taken.iter().map(ToString::to_string).collect();
        profile_name(stem, &taken)
    }

    #[test]
    fn skipped_configs_say_why() {
        let skipped: Skipped = vec![
            ("big.conf".into(), Unusable::TooBig),
            ("notes.txt".into(), Unusable::NotWireGuard),
            ("readme.conf".into(), Unusable::NotWireGuard),
        ];
        let said = "Skipped 2 that weren't WireGuard configs, 1 over 64 KiB";
        assert_eq!(skipped_summary(&skipped), said);
        assert_eq!(nothing_added(&skipped), said);
        assert_eq!(
            nothing_added(&skipped[1..]),
            "No WireGuard configs in notes.txt, readme.conf"
        );
        assert_eq!(nothing_added(&[]), "Nothing to add");
    }

    #[test]
    fn names_follow_the_python_rules() {
        assert_eq!(named("mullvad-se-sto-wg-001", &[]), "se-sto-wg-001");
        assert_eq!(named("ProtonVPN #NL 42", &[]), "nl-42");
        assert_eq!(named("My Home Server (backup)", &[]), "my-home-server");
        assert_eq!(named("---", &[]), "vpn");
        assert_eq!(named("home", &["home"]), "home-2");
        assert_eq!(named("home", &["home", "home-2"]), "home-3");
        assert_eq!(named("averyveryverylongname", &[]), "averyveryverylo");
        assert_eq!(
            named("averyveryverylongname", &["averyveryverylo"]),
            "averyveryver-2"
        );
    }

    #[test]
    fn a_thousand_files_with_the_same_name_all_get_one_that_an_interface_can_have() {
        let mut taken = BTreeSet::new();
        for _ in 0..1000 {
            let name = profile_name("averyveryverylongname", &taken);
            assert!(name.len() <= NAME_LENGTH, "{name}");
            assert!(taken.insert(name));
        }
        assert!(taken.contains("averyveryver-99"));
        assert!(taken.contains("averyveryve-100"));
        assert!(taken.contains("averyveryv-1000"));
    }
}
