use std::collections::BTreeMap;
use std::fmt::Write;
use std::io;
use std::os::fd::AsRawFd;
use std::os::fd::BorrowedFd;
use std::os::fd::OwnedFd;
use std::os::fd::RawFd;
use std::os::unix::net::UnixStream as StdUnixStream;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Mutex, PoisonError};

use rustix::io::Errno;
use rustix::net::AddressFamily;
use rustix::net::SocketFlags;
use rustix::net::SocketType;
use thiserror::Error;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::net::UnixStream;
use tokio::process::Child;
use zbus::zvariant::Value;

use super::desktop;
use super::icon_rect::IconRect;
use super::random_hex;
use super::user_manager::JobError;
use super::user_manager::UserManager;

pub const APP_SLICE: &str = "app-graphical.slice";
const UNIT_PREFIX: &str = "app-";
const UNIT_SUFFIX: &str = ".scope";
const LONGEST_UNIT_NAME: usize = 255;
const RANDOM_PART_LENGTH: usize = 8;
const COLLECT_WHEN_INACTIVE_OR_FAILED: &str = "inactive-or-failed";
const RELEASE: u8 = 1;
const ENTRY_SUFFIX: &str = ".desktop";
const NO_DESKTOP: &str = "mars";
const RANDOM_AFTER_INSTANCE: char = '@';
const PARTS_APART: char = '-';
const ESCAPE: u8 = b'\\';
const ESCAPED_BYTE: &[u8] = b"x";

static UNIT_LAUNCHES: Mutex<BTreeMap<String, UnitLaunch>> = Mutex::new(BTreeMap::new());
const ESCAPED_DIGITS: usize = 2;
const HEX: u32 = 16;
const PID_BYTES: usize = size_of::<u32>();

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppScope {
    pub unit: String,
    pub slice: String,
    pub description: String,
    pub source_path: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    NoWindow,
    NewWindow,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UnitLaunch {
    pub intent: Option<Intent>,
    pub from: Option<IconRect>,
    pub place: Option<String>,
}

#[derive(Debug, Error)]
pub enum AppStartError {
    #[error(transparent)]
    Start(#[from] io::Error),
    #[error("{0}")]
    Scope(#[from] JobError),
}

impl AppScope {
    #[must_use]
    pub fn properties(&self, pid: u32) -> Vec<(&'static str, Value<'_>)> {
        let mut properties = vec![
            ("Description", Value::from(self.description.as_str())),
            ("Slice", Value::from(self.slice.as_str())),
            ("PIDs", Value::from(vec![pid])),
            ("CollectMode", Value::from(COLLECT_WHEN_INACTIVE_OR_FAILED)),
        ];
        if let Some(source) = &self.source_path {
            properties.push((
                "SourcePath",
                Value::from(source.to_string_lossy().into_owned()),
            ));
        }
        properties
    }
}

pub fn set_launch(unit: &str, launch: UnitLaunch) {
    unit_launches(|launches| launches.insert(unit.to_string(), launch));
}

#[must_use]
pub fn take_launch(unit: &str) -> Option<UnitLaunch> {
    unit_launches(|launches| launches.remove(unit))
}

fn unit_launches<T>(change: impl FnOnce(&mut BTreeMap<String, UnitLaunch>) -> T) -> T {
    let mut launches = UNIT_LAUNCHES.lock().unwrap_or_else(PoisonError::into_inner);
    change(&mut launches)
}

#[must_use]
pub fn fresh_unit_name(app: &str) -> String {
    let launcher = desktop::current_desktops()
        .into_iter()
        .next()
        .unwrap_or_else(|| NO_DESKTOP.to_string());
    unit_name(&launcher, app, &random_hex())
}

#[must_use]
pub fn app_of_entry(desktop_id: &str) -> &str {
    desktop_id.strip_suffix(ENTRY_SUFFIX).unwrap_or(desktop_id)
}

fn unit_name(desktop: &str, app: &str, random_hex: &str) -> String {
    let random = random_hex.get(..RANDOM_PART_LENGTH).unwrap_or(random_hex);
    let desktop = escaped(desktop, LONGEST_UNIT_NAME);
    let named = |app: &str| format!("{UNIT_PREFIX}{desktop}-{app}-{random}{UNIT_SUFFIX}");
    let room_for_app = LONGEST_UNIT_NAME.saturating_sub(named("").len());
    named(&escaped(app, room_for_app))
}

fn escaped(name: &str, longest: usize) -> String {
    let mut out = String::new();
    for character in name.chars() {
        let mut piece = String::new();
        match character {
            '/' => piece.push('-'),
            '.' | '_' | ':' => piece.push(character),
            _ if character.is_ascii_alphanumeric() => piece.push(character),
            _ => {
                let mut bytes = [0_u8; 4];
                for byte in character.encode_utf8(&mut bytes).bytes() {
                    write!(piece, "\\x{byte:02x}").expect("writing to a String never fails");
                }
            }
        }
        if out.len() + piece.len() > longest {
            break;
        }
        out.push_str(&piece);
    }
    out
}

#[must_use]
pub fn desktop_id_of_unit(unit: &str) -> Option<String> {
    let name = unit.strip_prefix(UNIT_PREFIX)?.strip_suffix(UNIT_SUFFIX)?;
    let (named, random) = name
        .rsplit_once(RANDOM_AFTER_INSTANCE)
        .or_else(|| name.rsplit_once(PARTS_APART))?;
    if random.is_empty() || !random.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    let parts: Vec<&str> = named.split(PARTS_APART).collect();
    let id = match parts[..] {
        [id] | [_, id] => unescaped(id)?,
        _ => return None,
    };
    (!id.is_empty()).then(|| format!("{id}{ENTRY_SUFFIX}"))
}

fn unescaped(escaped: &str) -> Option<String> {
    let mut bytes = Vec::new();
    let mut rest = escaped.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        if byte != ESCAPE {
            bytes.push(byte);
            rest = after;
            continue;
        }
        let digits = after.strip_prefix(ESCAPED_BYTE)?;
        let hex = str::from_utf8(digits.get(..ESCAPED_DIGITS)?).ok()?;
        bytes.push(u8::from_str_radix(hex, HEX).ok()?);
        rest = &digits[ESCAPED_DIGITS..];
    }
    String::from_utf8(bytes).ok()
}

pub async fn spawn_in_new_scope(
    mut command: Command,
    scope: &AppScope,
    manager: &UserManager,
) -> Result<Child, AppStartError> {
    let (core_end, child_end) = rustix::net::socketpair(
        AddressFamily::UNIX,
        SocketType::STREAM,
        SocketFlags::CLOEXEC,
        None,
    )
    .map_err(io::Error::from)?;
    let core_end_number = core_end.as_raw_fd();
    let child_end_number = child_end.as_raw_fd();
    // SAFETY: setsid, close, getpid, write and read are async-signal-safe; errors are errnos.
    unsafe {
        command.pre_exec(move || held_until_released(core_end_number, child_end_number));
    }
    let spawning = tokio::task::spawn_blocking(move || {
        let spawned = tokio::process::Command::from(command).spawn();
        drop(child_end);
        spawned
    });
    let mut core_end = async_stream(core_end)?;
    let placed = match held_pid(&mut core_end).await {
        Ok(pid) => Some(
            manager
                .started_scope(&scope.unit, scope.properties(pid))
                .await,
        ),
        Err(_) => None,
    };
    if let Some(Ok(())) = placed {
        core_end.write_all(&[RELEASE]).await?;
    }
    drop(core_end);
    let spawned = spawning.await.map_err(io::Error::other)?;
    if let Some(Err(error)) = placed {
        return Err(error.into());
    }
    Ok(spawned?)
}

fn async_stream(end: OwnedFd) -> io::Result<UnixStream> {
    let end = StdUnixStream::from(end);
    end.set_nonblocking(true)?;
    UnixStream::from_std(end)
}

async fn held_pid(core_end: &mut UnixStream) -> io::Result<u32> {
    let mut pid = [0_u8; PID_BYTES];
    core_end.read_exact(&mut pid).await?;
    Ok(u32::from_ne_bytes(pid))
}

fn held_until_released(core_end: RawFd, child_end: RawFd) -> io::Result<()> {
    rustix::process::setsid()?;
    // SAFETY: core_end is this child's own copy of core's end, open since the fork, unused here.
    unsafe { rustix::io::close(core_end) };
    // SAFETY: child_end stays open in this process until exec closes it (CLOEXEC).
    let child_end = unsafe { BorrowedFd::borrow_raw(child_end) };
    let pid = rustix::process::getpid().as_raw_pid().cast_unsigned();
    rustix::io::write(child_end, &pid.to_ne_bytes())?;
    let mut answer = [0_u8; 1];
    match rustix::io::read(child_end, &mut answer)? {
        1 if answer[0] == RELEASE => Ok(()),
        _ => Err(Errno::CANCELED.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_units_launch_is_taken_once() {
        let unit = fresh_unit_name("steam");
        assert_eq!(take_launch(&unit), None);
        let launch = UnitLaunch {
            intent: Some(Intent::NewWindow),
            from: None,
            place: None,
        };
        set_launch(&unit, launch.clone());
        assert_eq!(take_launch(&unit), Some(launch));
        assert_eq!(take_launch(&unit), None);
    }

    #[test]
    fn units_are_named_as_uwsm_names_them() {
        assert_eq!(
            unit_name("Hyprland", "zen", "0b70bbdd1234abcd"),
            "app-Hyprland-zen-0b70bbdd.scope"
        );
        assert_eq!(
            unit_name("Hyprland", "zen-browser", "81da4feb"),
            "app-Hyprland-zen\\x2dbrowser-81da4feb.scope"
        );
        assert_eq!(
            unit_name("Hyprland", "org.gnome.Text Editor", "01234567"),
            "app-Hyprland-org.gnome.Text\\x20Editor-01234567.scope"
        );
        assert_eq!(
            unit_name("Hyprland", "café/x", "01234567"),
            "app-Hyprland-caf\\xc3\\xa9-x-01234567.scope"
        );
    }

    #[test]
    fn launchers_scopes_name_their_desktop_entry() {
        for (unit, id) in [
            (
                "app-glib-org.gnome.TextEditor-12345.scope",
                "org.gnome.TextEditor.desktop",
            ),
            (
                "app-flatpak-org.mozilla.firefox-4242.scope",
                "org.mozilla.firefox.desktop",
            ),
            (
                "app-Hyprland-zen\\x2dbrowser-81da4feb.scope",
                "zen-browser.desktop",
            ),
            ("app-mars\\x2dfiles-3162543.scope", "mars-files.desktop"),
            (
                "app-gnome-org.gnome.Nautilus@a1b2.scope",
                "org.gnome.Nautilus.desktop",
            ),
            (
                "app-org.gnome.Nautilus@a1b2.scope",
                "org.gnome.Nautilus.desktop",
            ),
            (
                "app-Hyprland-caf\\xc3\\xa9\\x20x-01234567.scope",
                "café x.desktop",
            ),
        ] {
            assert_eq!(desktop_id_of_unit(unit).as_deref(), Some(id), "{unit}");
        }
    }

    #[test]
    fn other_units_name_no_desktop_entry() {
        for unit in [
            "app-com.microsoft.VSCode-2498-work-1696809.scope",
            "app-Hyprland-steam-27d90c5d-work-429835.scope",
            "app-graphical.slice",
            "app-mars\\x2dvpn.slice",
            "app-com.mitchellh.ghostty.service",
            "app-zen.scope",
            "app-zen-.scope",
            "app--1234.scope",
            "app-glib-bad\\x2-1234.scope",
            "app-glib-bad\\xff-1234.scope",
            "session-2.scope",
        ] {
            assert_eq!(desktop_id_of_unit(unit), None, "{unit}");
        }
    }

    #[test]
    fn a_long_name_is_cut_between_escapes_to_fit_a_unit_name() {
        let long = "é".repeat(100);
        let unit = unit_name("Hyprland", &long, "01234567");
        assert!(unit.len() <= LONGEST_UNIT_NAME, "{}", unit.len());
        let app = unit
            .strip_prefix("app-Hyprland-")
            .and_then(|rest| rest.strip_suffix("-01234567.scope"))
            .unwrap();
        assert_eq!(app.len() % "\\xc3\\xa9".len(), 0, "{app}");
    }

    #[test]
    fn a_scope_carries_its_entry_and_slice() {
        let scope = AppScope {
            unit: "app-Hyprland-zen-01234567.scope".into(),
            slice: APP_SLICE.into(),
            description: "Zen Browser - Web Browser".into(),
            source_path: Some("/usr/share/applications/zen.desktop".into()),
        };
        let names: Vec<&str> = scope.properties(42).iter().map(|(name, _)| *name).collect();
        assert_eq!(
            names,
            ["Description", "Slice", "PIDs", "CollectMode", "SourcePath"]
        );
    }
}
