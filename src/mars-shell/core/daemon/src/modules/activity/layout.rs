use std::collections::BTreeMap;
use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;

use super::catalog::Feature;
use super::catalog::instance_of;
use super::cgroup::child_cgroups;
use super::cgroup::pids_under;
use super::off_list::OffList;
use super::off_list::instance_id;
use super::process::executable_name;
use super::row::Account;
use super::row::Action;
use super::row::Row;
use super::row::RowKind;
use super::row::State;
use crate::util::accounts;
use crate::util::desktop::App;
use crate::util::people::PEOPLE_UIDS;
use crate::util::unit_name::app_identifier;
use crate::util::unit_name::plain_name;
use crate::util::unit_name::shorter_guesses;
use crate::util::unit_name::without_random_suffix;
use crate::util::user_manager::CORE_UNIT;

const APP_SLICE: &str = "app.slice";
const SESSION_SLICE: &str = "session.slice";
const BACKGROUND_SLICE: &str = "background.slice";
const SLICE: &str = ".slice";
const APP_SLICE_PREFIX: &str = "app-";
const COUNTED_UNITS: [&str; 2] = [".service", ".scope"];
const CORE_ROW: &str = "core";
const SHELL_UNIT: &str = "mars-ui.service";
const MARS_PROGRAM: &str = "mars-";
const WORK_SCOPE: &str = "-work-";
const SCOPE: &str = ".scope";
const DESKTOP_UNITS: [&str; 2] = ["wayland-wm@", "mars-core-helper-"];
const SOUND_UNITS: [&str; 3] = [
    "pipewire.service",
    "wireplumber.service",
    "pipewire-pulse.service",
];
const PORTAL_UNIT: &str = "xdg-desktop-portal";
const SYSTEM_ROW: &str = "system/";
const APP_ROW: &str = "app/";
const SERVICES_ROW: &str = "services";
const OTHER_ROW: &str = "other";
const PERSON_ROW: &str = "person/";
const PEOPLES_SLICE: &str = "user.slice";
const PERSON_SLICE: &str = "user-";
const PERSON_MANAGER: &str = "user@";
const CGROUP_ROOT: &str = "/sys/fs/cgroup";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Places {
    pub cgroup_root: PathBuf,
    pub user: PathBuf,
    pub system: PathBuf,
    pub proc: PathBuf,
}

impl Places {
    #[must_use]
    pub(super) fn of_this_user() -> Places {
        let uid = rustix::process::getuid().as_raw();
        let cgroup_root = PathBuf::from(CGROUP_ROOT);
        Places {
            user: cgroup_root.join(format!("user.slice/user-{uid}.slice/user@{uid}.service")),
            system: cgroup_root.join("system.slice"),
            proc: PathBuf::from("/proc"),
            cgroup_root,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Window {
    pub pid: u32,
    pub address: String,
    pub title: String,
    pub class: String,
}

pub(super) struct Lookup<'lookup> {
    pub features: &'lookup [Feature],
    pub off: &'lookup OffList,
    pub desktops: &'lookup [String],
    pub app_named: &'lookup dyn Fn(&str) -> Option<App>,
    pub windows: &'lookup [Window],
}

#[derive(Clone, Debug)]
struct Unit {
    name: String,
    path: PathBuf,
}

fn units_below(dir: &Path) -> Vec<Unit> {
    let mut units = Vec::new();
    for name in child_cgroups(dir) {
        let path = dir.join(&name);
        if name.ends_with(SLICE) {
            units.extend(units_below(&path));
        } else if COUNTED_UNITS.iter().any(|suffix| name.ends_with(suffix)) {
            units.push(Unit { name, path });
        }
    }
    units
}

#[must_use]
pub(super) fn rows(places: &Places, lookup: &Lookup<'_>) -> Vec<Row> {
    let app_slice = places.user.join(APP_SLICE);
    let app_units = units_below(&app_slice);
    let system_units = units_below(&places.system);
    let units = Units {
        app_slice: &app_slice,
        app: &app_units,
        system: &system_units,
    };
    let session_units = units_below(&places.user.join(SESSION_SLICE));
    let shell_candidates: Vec<&Unit> = app_units.iter().chain(&session_units).collect();
    let mut mars: Vec<Row> = lookup
        .features
        .iter()
        .map(|feature| feature_row(feature, &units, lookup))
        .collect();
    mars.push(core_row(&shell_candidates));
    mars.push(shell_row(&shell_candidates));
    let claimed: Vec<&Path> = mars
        .iter()
        .flat_map(|row| &row.cgroups)
        .map(PathBuf::as_path)
        .collect();
    let is_unclaimed = |unit: &&Unit| !claimed.iter().any(|root| unit.path.starts_with(root));
    let unclaimed: Vec<&Unit> = app_units.iter().filter(is_unclaimed).collect();
    let mut system = BTreeMap::new();
    let apps = app_rows(&unclaimed, &places.proc, lookup, &mut system);
    for unit in session_units.iter().filter(is_unclaimed) {
        add_system_unit(&mut system, unit);
    }
    add_background_row(&mut system, &places.user);
    let mut all: Vec<Row> = mars
        .into_iter()
        .chain(apps)
        .chain(system.into_values())
        .collect();
    for row in &mut all {
        list_processes(row);
    }
    let people = person_rows(places);
    let other = other_row(places, &people);
    all.extend(people);
    all.push(services_row(&places.system, &all));
    all.push(other);
    all
}

fn add_background_row(system: &mut BTreeMap<String, Row>, user: &Path) {
    let background = user.join(BACKGROUND_SLICE);
    if !background.is_dir() {
        return;
    }
    let mut row = Row::plain(
        "background".into(),
        RowKind::System,
        "Background tasks".into(),
    );
    row.add_unit(BACKGROUND_SLICE, background);
    system.insert(row.id.clone(), row);
}

fn services_row(system_slice: &Path, rows: &[Row]) -> Row {
    let mut row = Row::plain(
        SERVICES_ROW.into(),
        RowKind::System,
        "System services".into(),
    );
    row.counted_elsewhere = rows
        .iter()
        .flat_map(|row| &row.cgroups)
        .filter(|cgroup| cgroup.starts_with(system_slice))
        .cloned()
        .collect();
    row.cgroups = vec![system_slice.to_path_buf()];
    row.busy_units_of = Some(system_slice.to_path_buf());
    row
}

fn person_rows(places: &Places) -> Vec<Row> {
    let slices = places.cgroup_root.join(PEOPLES_SLICE);
    child_cgroups(&slices)
        .iter()
        .filter_map(|slice| {
            let uid: u32 = slice
                .strip_prefix(PERSON_SLICE)?
                .strip_suffix(SLICE)?
                .parse()
                .ok()?;
            let path = slices.join(slice);
            let runs_a_session = path.join(format!("{PERSON_MANAGER}{uid}.service")).is_dir();
            if places.user.starts_with(&path) || !PEOPLE_UIDS.contains(&uid) || !runs_a_session {
                return None;
            }
            let name = accounts::shown_name(places.proc.parent()?, uid)?;
            let mut row = Row::plain(
                format!("{PERSON_ROW}{uid}"),
                RowKind::System,
                format!("{name}, signed in"),
            );
            row.cgroups = vec![path];
            Some(row)
        })
        .collect()
}

fn other_row(places: &Places, people: &[Row]) -> Row {
    let mut row = Row::plain(OTHER_ROW.into(), RowKind::System, "Other".into());
    row.cgroups = vec![places.cgroup_root.clone()];
    row.counted_elsewhere = vec![places.user.clone(), places.system.clone()];
    row.counted_elsewhere
        .extend(people.iter().flat_map(|person| person.cgroups.clone()));
    row
}

fn list_processes(row: &mut Row) {
    row.pids = row
        .cgroups
        .iter()
        .flat_map(|cgroup| pids_under(cgroup))
        .collect();
    for account in &mut row.accounts {
        account.pids = account
            .cgroup
            .iter()
            .flat_map(|cgroup| pids_under(cgroup))
            .collect();
    }
}

struct Units<'units> {
    app_slice: &'units Path,
    app: &'units [Unit],
    system: &'units [Unit],
}

fn feature_row(feature: &Feature, units: &Units<'_>, lookup: &Lookup<'_>) -> Row {
    let off = lookup.off;
    let mut row = Row::plain(feature.id.clone(), RowKind::Feature, feature.name.clone());
    row.glyph.clone_from(&feature.glyph);
    row.page.clone_from(&feature.page);
    row.requires.clone_from(&feature.requires);
    row.switchable = feature.switch;
    row.counted_in =
        (feature.slice.is_none() && feature.system_units.is_empty()).then_some(CORE_ROW);
    row.state = match (feature.switch, off.is_off(&feature.id)) {
        (false, _) => State::Always,
        (true, true) => State::Off,
        (true, false) => State::On,
    };
    let slice = feature
        .slice
        .as_deref()
        .map(|slice| slice_folder(units.app_slice, slice));
    if let Some(slice) = slice.as_ref().filter(|slice| slice.is_dir()) {
        row.cgroups.push(slice.clone());
    }
    let owned = units.app.iter().filter(|unit| {
        feature.owns_unit(&unit.name)
            || program_of(&unit.name, lookup.desktops)
                .is_some_and(|program| feature.starts_program(&program))
    });
    for unit in owned {
        row.units.push(unit.name.clone());
        if !slice
            .as_ref()
            .is_some_and(|slice| unit.path.starts_with(slice))
        {
            row.cgroups.push(unit.path.clone());
        }
    }
    for unit in units.system {
        if feature
            .system_units
            .iter()
            .any(|pattern| super::catalog::unit_matches(pattern, &unit.name))
        {
            row.cgroups.push(unit.path.clone());
        }
    }
    row.accounts = accounts(feature, units.app, off);
    row
}

#[must_use]
fn slice_folder(app_slice: &Path, slice: &str) -> PathBuf {
    let Some(below_app) = slice
        .strip_suffix(SLICE)
        .and_then(|name| name.strip_prefix(APP_SLICE_PREFIX))
    else {
        return app_slice.join(slice);
    };
    let mut folder = app_slice.to_path_buf();
    let mut name = APP_SLICE_PREFIX.trim_end_matches('-').to_string();
    for level in below_app.split('-') {
        name.push('-');
        name.push_str(level);
        folder.push(format!("{name}{SLICE}"));
    }
    folder
}

fn program_of(unit: &str, desktops: &[String]) -> Option<String> {
    let identifier = app_identifier(unit, desktops)?;
    Some(without_random_suffix(&identifier).to_string())
}

fn accounts(feature: &Feature, app_units: &[Unit], off: &OffList) -> Vec<Account> {
    let Some(template) = feature.instance_template() else {
        return Vec::new();
    };
    let mut accounts: BTreeMap<String, Account> = app_units
        .iter()
        .filter_map(|unit| {
            let instance = instance_of(template, &unit.name)?;
            let id = instance_id(&feature.id, instance);
            let state = if off.is_off(&id) {
                State::Off
            } else {
                State::On
            };
            let account = Account {
                name: instance.to_string(),
                cgroup: Some(unit.path.clone()),
                pids: Vec::new(),
                state,
                id,
            };
            Some((instance.to_string(), account))
        })
        .collect();
    for instance in off.instances_off(&feature.id) {
        accounts.entry(instance.clone()).or_insert_with(|| Account {
            id: instance_id(&feature.id, &instance),
            name: instance,
            cgroup: None,
            pids: Vec::new(),
            state: State::Off,
        });
    }
    accounts.into_values().collect()
}

fn core_row(candidates: &[&Unit]) -> Row {
    let mut row = Row::plain(CORE_ROW.into(), RowKind::Core, "Mars core".into());
    for unit in candidates.iter().filter(|unit| unit.name == CORE_UNIT) {
        row.add_unit(&unit.name, unit.path.clone());
    }
    row
}

fn shell_row(candidates: &[&Unit]) -> Row {
    let mut row = Row::plain("shell".into(), RowKind::Shell, "Shell".into());
    for unit in candidates.iter().filter(|unit| unit.name == SHELL_UNIT) {
        row.add_unit(&unit.name, unit.path.clone());
    }
    row
}

fn app_rows(
    units: &[&Unit],
    proc_root: &Path,
    lookup: &Lookup<'_>,
    system: &mut BTreeMap<String, Row>,
) -> Vec<Row> {
    let mut apps: BTreeMap<String, Row> = BTreeMap::new();
    let mut key_of_scope: HashMap<String, String> = HashMap::new();
    let (work, own): (Vec<&Unit>, Vec<&Unit>) = units
        .iter()
        .partition(|unit| unit.name.contains(WORK_SCOPE));
    for unit in own.into_iter().chain(work) {
        let Some(identifier) = app_identifier(&unit.name, lookup.desktops)
            .filter(|identifier| !identifier.starts_with(MARS_PROGRAM))
        else {
            add_system_unit(system, unit);
            continue;
        };
        let parent_key = unit
            .name
            .split_once(WORK_SCOPE)
            .and_then(|(app, _)| key_of_scope.get(&format!("{app}{SCOPE}")))
            .cloned();
        let Some((key, app)) = parent_key
            .map(|key| (key, None))
            .or_else(|| app_of(unit, &identifier, proc_root, lookup))
        else {
            add_system_unit(system, unit);
            continue;
        };
        key_of_scope.insert(unit.name.clone(), key.clone());
        let row = apps
            .entry(key.clone())
            .or_insert_with(|| new_app_row(&key, &identifier));
        if let Some(app) = app {
            row.name = app.name;
            row.icon = app.icon.unwrap_or_default();
        }
        row.add_unit(&unit.name, unit.path.clone());
    }
    apps.into_values().collect()
}

fn new_app_row(key: &str, identifier: &str) -> Row {
    let mut row = Row::plain(
        format!("{APP_ROW}{key}"),
        RowKind::App,
        without_random_suffix(identifier).to_string(),
    );
    row.state = State::On;
    row.actions = vec![Action::Quit, Action::ForceQuit];
    row
}

fn app_of(
    unit: &Unit,
    identifier: &str,
    proc_root: &Path,
    lookup: &Lookup<'_>,
) -> Option<(String, Option<App>)> {
    let pids = pids_under(&unit.path);
    let main_program = pids
        .first()
        .and_then(|pid| executable_name(proc_root, *pid));
    let classes: Vec<&str> = lookup
        .windows
        .iter()
        .filter(|window| pids.contains(&window.pid))
        .map(|window| window.class.as_str())
        .collect();
    let resolved = shorter_guesses(identifier)
        .into_iter()
        .chain(classes.iter().copied())
        .chain(main_program.as_deref())
        .find_map(lookup.app_named);
    match resolved {
        Some(app) => Some((app.name.to_lowercase(), Some(app))),
        None if !classes.is_empty() => {
            Some((without_random_suffix(identifier).to_lowercase(), None))
        }
        None => None,
    }
}

fn add_system_unit(system: &mut BTreeMap<String, Row>, unit: &Unit) {
    let (id, name, actions) = if DESKTOP_UNITS
        .iter()
        .any(|begins| unit.name.starts_with(begins))
    {
        ("desktop".to_string(), "Desktop".to_string(), Vec::new())
    } else if SOUND_UNITS.contains(&unit.name.as_str()) {
        (
            "sound".to_string(),
            "Sound".to_string(),
            vec![Action::Restart],
        )
    } else if unit.name.starts_with(PORTAL_UNIT) {
        (
            "portals".to_string(),
            "Portals".to_string(),
            vec![Action::Restart],
        )
    } else {
        (
            format!("{SYSTEM_ROW}{}", unit.name),
            plain_name(&unit.name),
            Vec::new(),
        )
    };
    let row = system.entry(id.clone()).or_insert_with(|| {
        let mut row = Row::plain(id, RowKind::System, name);
        row.actions = actions;
        row
    });
    row.add_unit(&unit.name, unit.path.clone());
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    const UNITS: [&str; 22] = [
        "user/app.slice/app-mars\\x2ddictation.slice/mars-dictate.service",
        "user/app.slice/app-mars\\x2dinbox.slice/mars-inbox@gmail.service",
        "system/mars-camera.service",
        "user/session.slice/mars-core.service",
        "user/session.slice/mars-ui.service",
        "user/app.slice/app-Hyprland-com.marslinux.settings-0a1b2c3d.scope",
        "user/app.slice/app-Hyprland-com.marslinux.files-5e6f7a8b.scope",
        "user/app.slice/app-graphical.slice/app-Hyprland-zen\\x2dbrowser-81da4feb.scope",
        "user/app.slice/app-graphical.slice/app-Hyprland-hypridle-459da4d5.scope",
        "user/app.slice/app-graphical.slice/app-Hyprland-code-652c42b4.scope",
        "user/app.slice/app-graphical.slice/app-Hyprland-browser\\x2dlauncher-5e7a11c0.scope",
        "user/app.slice/app-graphical.slice/app-Hyprland-mars\\x2dcaret-d7c7fd39.scope",
        "user/app.slice/app-graphical.slice/app-Hyprland-wl\\x2dpaste-1a2b3c4d.scope",
        "user/app.slice/app-com.microsoft.VSCode-2498.scope",
        "user/app.slice/app-com.microsoft.VSCode-2498-work-300.scope",
        "user/app.slice/app-Hyprland-com.mitchellh.ghostty-6c1f00aa.scope",
        "user/app.slice/xdg-desktop-portal-gtk.service",
        "user/session.slice/wayland-wm@hyprland.desktop.service",
        "user/session.slice/pipewire.service",
        "user/session.slice/wireplumber.service",
        "system/system-mars\\x2dvpn\\x2dkillswitch.slice/mars-vpn-killswitch@wg0.service",
        "system/sshd.service",
    ];

    fn tree(test: &str) -> Places {
        let root =
            std::env::temp_dir().join(format!("activity-layout-{test}-{}", std::process::id()));
        for unit in UNITS {
            fs::create_dir_all(root.join(unit)).unwrap();
        }
        let app_slice = root.join("user/app.slice");
        fs::write(
            app_slice.join(
                "app-graphical.slice/app-Hyprland-zen\\x2dbrowser-81da4feb.scope/cgroup.procs",
            ),
            "100\n",
        )
        .unwrap();
        fs::write(
            app_slice.join("app-com.microsoft.VSCode-2498.scope/cgroup.procs"),
            "200\n",
        )
        .unwrap();
        fs::write(
            app_slice.join(
                "app-graphical.slice/app-Hyprland-browser\\x2dlauncher-5e7a11c0.scope/cgroup.procs",
            ),
            "300\n",
        )
        .unwrap();
        fs::write(
            app_slice.join("app-Hyprland-com.mitchellh.ghostty-6c1f00aa.scope/cgroup.procs"),
            "400\n",
        )
        .unwrap();
        fs::create_dir_all(root.join("proc/300")).unwrap();
        std::os::unix::fs::symlink("/opt/zen/zen", root.join("proc/300/exe")).unwrap();
        Places {
            user: root.join("user"),
            system: root.join("system"),
            proc: root.join("proc"),
            cgroup_root: root,
        }
    }

    fn features() -> Vec<Feature> {
        let feature = |id: &str, slice: Option<&str>, units: &[&str]| Feature {
            id: id.into(),
            name: id.into(),
            slice: slice.map(str::to_string),
            units: units.iter().map(ToString::to_string).collect(),
            switch: true,
            ..Feature::default()
        };
        vec![
            feature(
                "dictation",
                Some("app-mars\\x2ddictation.slice"),
                &["mars-dictate.service"],
            ),
            Feature {
                instances: true,
                ..feature(
                    "inbox",
                    Some("app-mars\\x2dinbox.slice"),
                    &["mars-inbox@*.service"],
                )
            },
            Feature {
                system_units: vec!["mars-camera.service".into()],
                ..feature("camera", None, &[])
            },
            Feature {
                system_units: vec!["mars-vpn-killswitch@*.service".into()],
                ..feature("vpn", Some("app-mars\\x2dvpn.slice"), &[])
            },
            Feature {
                start: vec!["mars-caret".into()],
                ..feature("laptop", Some("app-mars\\x2dlaptop.slice"), &[])
            },
            Feature {
                start: vec!["sh -c 'cliphist wipe; exec wl-paste --watch cliphist store'".into()],
                ..feature("clipboard", Some("app-mars\\x2dclipboard.slice"), &[])
            },
        ]
    }

    fn installed(identifier: &str) -> Option<App> {
        let app = |name: &str, icon: &str| App {
            name: name.into(),
            display_name: name.into(),
            icon: Some(icon.into()),
        };
        match identifier {
            "zen" => Some(app("Zen Browser", "zen-browser")),
            "code" => Some(app("Visual Studio Code", "vscode")),
            "com.marslinux.settings" => Some(app("Settings", "com.marslinux.settings")),
            "com.marslinux.files" => Some(app("Files", "com.marslinux.files")),
            "com.mitchellh.ghostty" => Some(app("Ghostty", "com.mitchellh.ghostty")),
            _ => None,
        }
    }

    fn laid_out(test: &str) -> Vec<Row> {
        let places = tree(test);
        let mut off = OffList::default();
        off.set("inbox/slack", false);
        let windows = [
            Window {
                pid: 100,
                address: "0x1".into(),
                title: String::new(),
                class: "zen".into(),
            },
            Window {
                pid: 200,
                address: "0x2".into(),
                title: String::new(),
                class: "code".into(),
            },
            Window {
                pid: 400,
                address: "0x3".into(),
                title: String::new(),
                class: "zen".into(),
            },
        ];
        let lookup = Lookup {
            features: &features(),
            off: &off,
            desktops: &["Hyprland".to_string()],
            app_named: &installed,
            windows: &windows,
        };
        let rows = rows(&places, &lookup);
        fs::remove_dir_all(places.user.parent().unwrap()).unwrap();
        rows
    }

    #[test]
    fn a_slice_below_another_is_found_in_its_parents_folder() {
        let app = Path::new("/app.slice");
        assert_eq!(
            slice_folder(app, "app-mars\\x2ddictation.slice"),
            app.join("app-mars\\x2ddictation.slice")
        );
        assert_eq!(
            slice_folder(app, "app-mars\\x2dextensions-my\\x2dnotes.slice"),
            app.join("app-mars\\x2dextensions.slice")
                .join("app-mars\\x2dextensions-my\\x2dnotes.slice")
        );
    }

    fn row<'rows>(rows: &'rows [Row], id: &str) -> &'rows Row {
        rows.iter()
            .find(|row| row.id == id)
            .unwrap_or_else(|| panic!("no row {id}"))
    }

    fn names(paths: &[PathBuf]) -> Vec<String> {
        paths
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().to_string())
            .collect()
    }

    fn folders(row: &Row) -> Vec<String> {
        names(&row.cgroups)
    }

    #[test]
    fn features_count_their_slice_units_left_outside_it_and_root_units() {
        let rows = laid_out("features");
        assert_eq!(
            folders(row(&rows, "dictation")),
            ["app-mars\\x2ddictation.slice"]
        );
        assert_eq!(folders(row(&rows, "camera")), ["mars-camera.service"]);
        assert_eq!(row(&rows, "camera").counted_in, None);
        assert_eq!(
            folders(row(&rows, "vpn")),
            ["mars-vpn-killswitch@wg0.service"]
        );
        assert_eq!(
            folders(row(&rows, "laptop")),
            ["app-Hyprland-mars\\x2dcaret-d7c7fd39.scope"]
        );
        assert_eq!(
            folders(row(&rows, "clipboard")),
            ["app-Hyprland-wl\\x2dpaste-1a2b3c4d.scope"]
        );
        assert_eq!(folders(row(&rows, "shell")), ["mars-ui.service"]);
        let accounts: Vec<(&str, State)> = row(&rows, "inbox")
            .accounts
            .iter()
            .map(|account| (account.id.as_str(), account.state))
            .collect();
        assert_eq!(
            accounts,
            [("inbox/gmail", State::On), ("inbox/slack", State::Off)]
        );
    }

    #[test]
    fn apps_are_named_by_their_windows_programs_and_work_scopes_and_merge() {
        let rows = laid_out("apps");
        let code = row(&rows, "app/visual studio code");
        assert_eq!(
            code.units,
            [
                "app-com.microsoft.VSCode-2498.scope",
                "app-Hyprland-code-652c42b4.scope",
                "app-com.microsoft.VSCode-2498-work-300.scope"
            ]
        );
        assert_eq!(
            row(&rows, "app/zen browser").units,
            [
                "app-Hyprland-browser\\x2dlauncher-5e7a11c0.scope",
                "app-Hyprland-zen\\x2dbrowser-81da4feb.scope"
            ]
        );
        assert_eq!(code.icon, "vscode");
        assert_eq!(
            row(&rows, "app/zen browser").actions,
            [Action::Quit, Action::ForceQuit]
        );
        assert_eq!(
            row(&rows, "app/settings").units,
            ["app-Hyprland-com.marslinux.settings-0a1b2c3d.scope"]
        );
        assert_eq!(
            row(&rows, "app/files").units,
            ["app-Hyprland-com.marslinux.files-5e6f7a8b.scope"]
        );
        let apps = rows.iter().filter(|row| row.kind == RowKind::App).count();
        assert_eq!(apps, 5);
    }

    #[test]
    fn a_terminal_scope_keeps_its_name_when_an_app_it_started_has_a_window() {
        let rows = laid_out("terminal");
        assert_eq!(
            row(&rows, "app/ghostty").units,
            ["app-Hyprland-com.mitchellh.ghostty-6c1f00aa.scope"]
        );
        assert_eq!(row(&rows, "app/ghostty").name, "Ghostty");
    }

    #[test]
    fn a_scope_whose_identifier_names_no_app_is_named_by_its_window() {
        let rows = laid_out("unknown-identifier");
        assert!(
            row(&rows, "app/visual studio code")
                .units
                .contains(&"app-com.microsoft.VSCode-2498.scope".to_string())
        );
    }

    #[test]
    fn system_services_and_other_come_last_and_leave_out_what_other_rows_count() {
        let rows = laid_out("outside");
        let system: Vec<&str> = rows
            .iter()
            .filter(|row| row.kind == RowKind::System)
            .map(|row| row.id.as_str())
            .collect();
        assert_eq!(system[system.len() - 2..], ["services", "other"]);
        let services = row(&rows, "services");
        assert_eq!(services.name, "System services");
        assert_eq!(folders(services), ["system"]);
        assert_eq!(
            names(&services.counted_elsewhere),
            ["mars-camera.service", "mars-vpn-killswitch@wg0.service"]
        );
        assert_eq!(services.busy_units_of, services.cgroups.first().cloned());
        let other = row(&rows, "other");
        assert_eq!(names(&other.counted_elsewhere), ["user", "system"]);
        for counted in &other.counted_elsewhere {
            assert_eq!(
                counted.parent(),
                other.cgroups.first().map(PathBuf::as_path)
            );
        }
        assert!(services.pids.is_empty() && other.pids.is_empty());
        assert!(services.actions.is_empty() && other.actions.is_empty());
    }

    #[test]
    fn someone_else_signed_in_is_one_row_that_names_none_of_their_apps() {
        let places = tree("people");
        let slices = places.cgroup_root.join("user.slice");
        for folder in [
            "user-1001.slice/user@1001.service/app.slice/app-Hyprland-secret-1a2b3c4d.scope",
            "user-1002.slice/session-9.scope",
            "user-0.slice/user@0.service",
        ] {
            fs::create_dir_all(slices.join(folder)).unwrap();
        }
        fs::create_dir_all(places.cgroup_root.join("etc")).unwrap();
        fs::write(
            places.cgroup_root.join("etc/passwd"),
            "bob:x:1001:1001:Bob Ross:/home/bob:/usr/bin/zsh\n\
             eve:x:1002:1002::/home/eve:/usr/bin/zsh\n",
        )
        .unwrap();
        let rows = person_rows(&places);
        let [bob] = rows.as_slice() else {
            panic!("one person is signed in: {rows:?}")
        };
        assert_eq!(bob.name, "Bob Ross, signed in");
        assert_eq!(bob.cgroups, [slices.join("user-1001.slice")]);
        assert!(bob.pids.is_empty() && bob.actions.is_empty() && bob.units.is_empty());
        let other = other_row(&places, &rows);
        assert!(other.counted_elsewhere.contains(&bob.cgroups[0]));
        fs::remove_dir_all(&places.cgroup_root).unwrap();
    }

    #[test]
    fn system_rows_fold_sound_and_portals_and_never_restart_the_desktop() {
        let rows = laid_out("system");
        assert_eq!(
            row(&rows, "sound").units,
            ["pipewire.service", "wireplumber.service"]
        );
        assert_eq!(row(&rows, "sound").actions, [Action::Restart]);
        assert_eq!(
            row(&rows, "portals").units,
            ["xdg-desktop-portal-gtk.service"]
        );
        assert!(row(&rows, "desktop").actions.is_empty());
        let hypridle = row(&rows, "system/app-Hyprland-hypridle-459da4d5.scope");
        assert_eq!(hypridle.kind, RowKind::System);
    }
}
