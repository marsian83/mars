use std::collections::{HashMap, HashSet};
use std::env;
use std::fmt::Write;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use thiserror::Error;

use super::exec_line;
use super::exec_line::EntryFields;
use super::exec_line::ExecError;
use super::shell_words::shell_argv;

pub(crate) const VSCODE_DESKTOP_IDS: [&str; 4] = [
    "com.microsoft.VSCode.desktop",
    "code.desktop",
    "code-oss.desktop",
    "visual-studio-code.desktop",
];

const DEFAULT_DATA_DIRS: &str = "/usr/local/share:/usr/share";
const MOST_DASHES_TRIED: usize = 4;
const ANY_EXECUTE_BIT: u32 = 0o111;
const BINARY_PACKAGE_SUFFIX: &str = "-bin";

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct App {
    pub name: String,
    pub display_name: String,
    pub icon: Option<String>,
}

impl App {
    fn of(entry: &Entry) -> App {
        App {
            name: entry.name.clone(),
            display_name: entry.display_name.clone(),
            icon: entry.icon.clone(),
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct AppIndex {
    entries: Vec<Entry>,
    exact_ids: HashMap<String, usize>,
    ids: HashMap<String, App>,
    window_classes: HashMap<String, App>,
    short_names: HashMap<String, App>,
    programs: HashMap<String, App>,
}

impl AppIndex {
    #[must_use]
    pub(crate) fn of(entries: &[Entry]) -> AppIndex {
        let desktops = current_desktops();
        let (shown, hidden): (Vec<&Entry>, Vec<&Entry>) = entries
            .iter()
            .partition(|entry| entry.should_show(&desktops));
        let mut index = AppIndex {
            programs: programs_of_one_app(&shown),
            ..AppIndex::default()
        };
        for entry in shown.into_iter().chain(hidden) {
            let id = identity_key(&entry.id);
            index
                .short_names
                .entry(last_dotted_part(&id).to_string())
                .or_insert_with(|| App::of(entry));
            if let Some(wm_class) = &entry.wm_class {
                index
                    .window_classes
                    .entry(wm_class.to_lowercase())
                    .or_insert_with(|| App::of(entry));
            }
            index.ids.entry(id).or_insert_with(|| App::of(entry));
        }
        index.exact_ids = entries
            .iter()
            .enumerate()
            .map(|(at, entry)| (entry.id.clone(), at))
            .collect();
        index.entries = entries.to_vec();
        index
    }

    #[must_use]
    pub(crate) fn entry(&self, id: &str) -> Option<&Entry> {
        self.exact_ids.get(id).map(|&at| &self.entries[at])
    }

    #[must_use]
    pub(crate) fn entries(&self) -> &[Entry] {
        &self.entries
    }

    #[must_use]
    pub(crate) fn read(dirs: &[PathBuf], langs: &[String], path: &[PathBuf]) -> AppIndex {
        AppIndex::of(&all(dirs, langs, path))
    }

    #[must_use]
    pub(crate) fn app_for(&self, identifier: &str) -> Option<App> {
        let key = identity_key(identifier);
        if key.is_empty() {
            return None;
        }
        let without_bin = key.strip_suffix(BINARY_PACKAGE_SUFFIX).unwrap_or(&key);
        [key.as_str(), without_bin]
            .into_iter()
            .find_map(|name| self.named(name))
            .cloned()
    }

    fn named(&self, name: &str) -> Option<&App> {
        self.ids
            .get(name)
            .or_else(|| self.window_classes.get(name))
            .or_else(|| self.short_names.get(name))
            .or_else(|| self.ids.get(last_dotted_part(name)))
            .or_else(|| self.programs.get(name))
    }
}

fn programs_of_one_app(shown: &[&Entry]) -> HashMap<String, App> {
    let mut starters: HashMap<String, Vec<&Entry>> = HashMap::new();
    for entry in shown {
        let program = program_name(&entry.executable);
        if !program.is_empty() {
            starters.entry(program).or_default().push(entry);
        }
    }
    starters
        .into_iter()
        .filter_map(|(program, entries)| match entries.as_slice() {
            [only] => Some((program, App::of(only))),
            _ => None,
        })
        .collect()
}

fn program_name(executable: &str) -> String {
    executable
        .rsplit('/')
        .next()
        .unwrap_or(executable)
        .to_lowercase()
}

fn identity_key(identifier: &str) -> String {
    let trimmed = identifier.trim();
    trimmed
        .strip_suffix(".desktop")
        .unwrap_or(trimmed)
        .to_lowercase()
}

fn last_dotted_part(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

struct IndexRead {
    folders_changed_at: Vec<Option<SystemTime>>,
    index: Arc<AppIndex>,
}

static INSTALLED_APPS: Mutex<Option<IndexRead>> = Mutex::new(None);

#[must_use]
pub(crate) fn installed_apps() -> Arc<AppIndex> {
    let dirs = data_dirs();
    let folders_changed_at = application_folders_changed_at(&dirs);
    let mut last_read = INSTALLED_APPS
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if let Some(read) = last_read
        .as_ref()
        .filter(|read| read.folders_changed_at == folders_changed_at)
    {
        return Arc::clone(&read.index);
    }
    let index = Arc::new(AppIndex::read(&dirs, &languages(), &path_dirs()));
    *last_read = Some(IndexRead {
        folders_changed_at,
        index: Arc::clone(&index),
    });
    index
}

pub(crate) fn forget_installed_apps() {
    *INSTALLED_APPS
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = None;
}

#[must_use]
pub(crate) fn application_folders_changed_at(dirs: &[PathBuf]) -> Vec<Option<SystemTime>> {
    dirs.iter()
        .map(|dir| {
            fs::metadata(dir.join("applications"))
                .and_then(|metadata| metadata.modified())
                .ok()
        })
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Entry {
    pub id: String,
    pub name: String,
    pub display_name: String,
    pub generic_name: String,
    pub keywords: Vec<String>,
    pub executable: String,
    pub exec: String,
    pub icon: Option<String>,
    pub glyph: Option<String>,
    pub wm_class: Option<String>,
    pub terminal: bool,
    pub dbus_activatable: bool,
    pub no_display: bool,
    pub only_show_in: Vec<String>,
    pub not_show_in: Vec<String>,
    pub actions: Vec<Action>,
    pub mime_types: Vec<String>,
    pub categories: Vec<String>,
    pub data_dir: PathBuf,
    pub file: PathBuf,
    pub working_dir: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Action {
    pub id: String,
    pub label: String,
    pub exec: String,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub(crate) enum StartError {
    #[error("{entry} has no action {action}")]
    NoAction { entry: String, action: String },
    #[error("{entry}: {reason}")]
    Exec { entry: String, reason: ExecError },
}

impl Entry {
    #[must_use]
    pub(crate) fn should_show(&self, desktops: &[String]) -> bool {
        if self.no_display {
            return false;
        }
        if !self.only_show_in.is_empty() {
            return desktops
                .iter()
                .any(|desktop| self.only_show_in.contains(desktop));
        }
        !desktops
            .iter()
            .any(|desktop| self.not_show_in.contains(desktop))
    }

    pub(crate) fn command_lines(
        &self,
        action: Option<&str>,
        files: &[String],
    ) -> Result<Vec<Vec<String>>, StartError> {
        let exec = match action {
            None => &self.exec,
            Some(action) => {
                &self
                    .actions
                    .iter()
                    .find(|listed| listed.id == action)
                    .ok_or_else(|| StartError::NoAction {
                        entry: self.id.clone(),
                        action: action.to_string(),
                    })?
                    .exec
            }
        };
        let fields = EntryFields {
            name: &self.name,
            icon: self.icon.as_deref(),
            file: &self.file,
        };
        exec_line::command_lines(exec, fields, files).map_err(|reason| StartError::Exec {
            entry: self.id.clone(),
            reason,
        })
    }

    #[must_use]
    pub(crate) fn description(&self) -> String {
        if self.generic_name.is_empty() || self.generic_name == self.name {
            return self.name.clone();
        }
        format!("{} - {}", self.name, self.generic_name)
    }

    #[must_use]
    pub(crate) fn window_classes(&self) -> Vec<String> {
        let id = identity_key(&self.id);
        let program = program_name(&self.executable);
        let without_bin = program
            .strip_suffix(BINARY_PACKAGE_SUFFIX)
            .unwrap_or(&program)
            .to_string();
        let mut classes: Vec<String> = Vec::new();
        let named = self.wm_class.iter().map(|class| class.to_lowercase());
        let guesses = [
            id.clone(),
            last_dotted_part(&id).to_string(),
            program,
            without_bin,
        ];
        for class in named.chain(guesses) {
            if !class.is_empty() && !classes.contains(&class) {
                classes.push(class);
            }
        }
        classes
    }
}

#[must_use]
pub(crate) fn current_desktops() -> Vec<String> {
    env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .filter(|desktop| !desktop.is_empty())
        .map(String::from)
        .collect()
}

#[must_use]
pub(crate) fn all(dirs: &[PathBuf], langs: &[String], path: &[PathBuf]) -> Vec<Entry> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for dir in dirs {
        let apps = dir.join("applications");
        let mut files = Vec::new();
        walk(&apps, &apps, &mut files);
        files.sort();
        for (id, file) in files {
            if !seen.insert(id.clone()) {
                continue;
            }
            if let Some(found) = fs::read_to_string(&file)
                .ok()
                .and_then(|text| entry(&id, &text, langs, path))
            {
                out.push(Entry {
                    data_dir: dir.clone(),
                    file,
                    ..found
                });
            }
        }
    }
    out
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(listing) = fs::read_dir(dir) else {
        return;
    };
    for dir_entry in listing.flatten() {
        let path = dir_entry.path();
        if dir_entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            walk(root, &path, out);
        } else if path
            .extension()
            .is_some_and(|extension| extension == "desktop")
            && let Ok(relative) = path.strip_prefix(root)
        {
            out.push((relative.to_string_lossy().replace('/', "-"), path));
        }
    }
}

#[must_use]
fn entry(id: &str, text: &str, langs: &[String], path: &[PathBuf]) -> Option<Entry> {
    let fields = group(text, "Desktop Entry");
    let field = |key: &str| fields.get(key).map(String::as_str);
    if field("Type") != Some("Application") || field("Hidden") == Some("true") {
        return None;
    }
    if let Some(try_exec) = field("TryExec").filter(|program| !program.is_empty())
        && !installed(try_exec, path)
    {
        return None;
    }
    if let Some(exec) = field("Exec").filter(|exec| !exec.is_empty()) {
        let program = shell_argv(exec)?.into_iter().next()?;
        if !installed(&program, path) {
            return None;
        }
    }
    let translated = |key: &str| localized(&fields, key, langs);
    let name = translated("Name").unwrap_or_default();
    Some(Entry {
        id: id.to_string(),
        display_name: translated("X-GNOME-FullName").unwrap_or_else(|| name.clone()),
        name,
        generic_name: translated("GenericName").unwrap_or_default(),
        keywords: semicolon_list(translated("Keywords").as_deref()),
        executable: field("Exec").map(executable_word).unwrap_or_default(),
        exec: field("Exec").unwrap_or_default().to_string(),
        icon: translated("Icon")
            .filter(|icon| !icon.is_empty())
            .map(|icon| icon_string(&icon)),
        glyph: field("X-Mars-Glyph")
            .filter(|glyph| !glyph.is_empty())
            .map(String::from),
        wm_class: field("StartupWMClass")
            .filter(|class| !class.is_empty())
            .map(String::from),
        terminal: field("Terminal") == Some("true"),
        dbus_activatable: field("DBusActivatable") == Some("true"),
        no_display: field("NoDisplay") == Some("true"),
        only_show_in: semicolon_list(field("OnlyShowIn")),
        not_show_in: semicolon_list(field("NotShowIn")),
        actions: actions(text, field("Actions"), langs),
        mime_types: semicolon_list(field("MimeType")),
        categories: semicolon_list(field("Categories")),
        data_dir: PathBuf::new(),
        file: PathBuf::new(),
        working_dir: field("Path")
            .filter(|folder| !folder.is_empty())
            .map(PathBuf::from),
    })
}

fn actions(text: &str, listed: Option<&str>, langs: &[String]) -> Vec<Action> {
    semicolon_list(listed)
        .into_iter()
        .map(|id| {
            let fields = group(text, &format!("Desktop Action {id}"));
            Action {
                label: localized(&fields, "Name", langs).unwrap_or_default(),
                exec: fields.get("Exec").cloned().unwrap_or_default(),
                id,
            }
        })
        .collect()
}

#[must_use]
pub(crate) fn semicolon_list(value: Option<&str>) -> Vec<String> {
    value
        .map(|value| {
            value
                .split(';')
                .filter(|item| !item.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

fn executable_word(exec: &str) -> String {
    exec.trim_start_matches(' ')
        .split(' ')
        .next()
        .unwrap_or("")
        .to_string()
}

#[must_use]
pub(crate) fn localized(
    fields: &HashMap<String, String>,
    key: &str,
    langs: &[String],
) -> Option<String> {
    langs
        .iter()
        .find_map(|lang| fields.get(&format!("{key}[{lang}]")))
        .or_else(|| fields.get(key))
        .cloned()
}

#[must_use]
pub(crate) fn icon_string(icon: &str) -> String {
    if icon.starts_with('/') {
        return icon.to_string();
    }
    match icon.rsplit_once('.') {
        Some((stem, "png" | "xpm" | "svg")) => stem.to_string(),
        _ => icon.to_string(),
    }
}

#[must_use]
pub(crate) fn data_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![super::xdg::data()];
    let data = env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_DATA_DIRS.into());
    dirs.extend(
        data.split(':')
            .filter(|dir| !dir.is_empty())
            .map(PathBuf::from),
    );
    dirs
}

#[must_use]
pub(crate) fn languages() -> Vec<String> {
    let get = |name: &str| env::var(name).ok().filter(|value| !value.is_empty());
    let value = get("LANGUAGE")
        .or_else(|| get("LC_ALL"))
        .or_else(|| get("LC_MESSAGES"))
        .or_else(|| get("LANG"));
    let mut out = Vec::new();
    for locale in value
        .unwrap_or_default()
        .split(':')
        .filter(|locale| !locale.is_empty())
    {
        for variant in variants(locale) {
            if !out.contains(&variant) {
                out.push(variant);
            }
        }
    }
    if !out.iter().any(|lang| lang == "C") {
        out.push("C".into());
    }
    out
}

fn variants(locale: &str) -> Vec<String> {
    let (rest, modifier) = match locale.split_once('@') {
        Some((rest, modifier)) => (rest, Some(modifier)),
        None => (locale, None),
    };
    let (rest, codeset) = match rest.split_once('.') {
        Some((rest, codeset)) => (rest, Some(codeset)),
        None => (rest, None),
    };
    let (lang, territory) = match rest.split_once('_') {
        Some((lang, territory)) => (lang, Some(territory)),
        None => (rest, None),
    };
    let modifiers = if modifier.is_some() {
        vec![modifier, None]
    } else {
        vec![None]
    };
    let mut out = Vec::new();
    for modifier in modifiers {
        for territory in [territory, None] {
            for codeset in [codeset, None] {
                let mut variant = lang.to_string();
                if let Some(territory) = territory {
                    write!(variant, "_{territory}").expect("writing to a String never fails");
                }
                if let Some(codeset) = codeset {
                    write!(variant, ".{codeset}").expect("writing to a String never fails");
                }
                if let Some(modifier) = modifier {
                    write!(variant, "@{modifier}").expect("writing to a String never fails");
                }
                if !out.contains(&variant) {
                    out.push(variant);
                }
            }
        }
    }
    out
}

#[must_use]
pub(crate) fn find(ids: &[String], dirs: &[PathBuf], langs: &[String]) -> Option<App> {
    let path = path_dirs();
    ids.iter().find_map(|id| lookup(id, dirs, langs, &path))
}

fn lookup(id: &str, dirs: &[PathBuf], langs: &[String], path: &[PathBuf]) -> Option<App> {
    if !id.ends_with(".desktop") || id.contains('/') {
        return None;
    }
    for dir in dirs {
        let apps = dir.join("applications");
        for relative in candidates(id) {
            if let Ok(text) = fs::read_to_string(apps.join(&relative)) {
                return load(&text, langs, path);
            }
        }
    }
    None
}

fn candidates(id: &str) -> Vec<String> {
    let mut out = vec![id.to_string()];
    let dashes: Vec<usize> = id
        .match_indices('-')
        .map(|(at, _)| at)
        .take(MOST_DASHES_TRIED)
        .collect();
    for mask in 1_u32..(1 << dashes.len()) {
        let mut candidate = id.to_string().into_bytes();
        for (bit, &at) in dashes.iter().enumerate() {
            if mask & (1 << bit) != 0 {
                candidate[at] = b'/';
            }
        }
        out.push(String::from_utf8(candidate).expect("an ASCII dash replaced by a slash"));
    }
    out
}

fn load(text: &str, langs: &[String], path: &[PathBuf]) -> Option<App> {
    entry("", text, langs, path).map(|found| App::of(&found))
}

#[must_use]
fn group(text: &str, name: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == format!("[{name}]");
        } else if inside
            && !line.starts_with('#')
            && let Some((key, value)) = line.split_once('=')
        {
            out.insert(key.trim().to_string(), unescape(value.trim()));
        }
    }
    out
}

fn unescape(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') | None => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
        }
    }
    out
}

#[must_use]
pub(crate) fn path_dirs() -> Vec<PathBuf> {
    env::var_os("PATH")
        .map(|path| env::split_paths(&path).collect())
        .unwrap_or_default()
}

#[must_use]
pub(crate) fn installed(program: &str, path: &[PathBuf]) -> bool {
    if program.contains('/') {
        return is_executable(Path::new(program));
    }
    path.iter().any(|dir| is_executable(&dir.join(program)))
}

fn is_executable(path: &Path) -> bool {
    path.metadata().is_ok_and(|metadata| {
        metadata.is_file() && metadata.permissions().mode() & ANY_EXECUTE_BIT != 0
    })
}

#[cfg(test)]
mod tests;
