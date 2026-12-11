use serde_json::{Value, json};
use tokio::fs;

use crate::util::desktop;
use crate::util::file_chooser::AskingApp;
use crate::util::unit_name::{app_identifier, shorter_guesses};

const APP_UNIT_PREFIX: &str = "app-";
const APP_UNIT_SUFFIXES: [&str; 2] = [".scope", ".service"];
const INBOX_DAEMON_UNIT: &str = "mars-inbox@";
const ARGUMENT_END: char = '\0';

#[derive(Clone, Debug, PartialEq)]
pub struct Requester {
    pub app: Option<String>,
    pub icon: Option<String>,
    pub process: String,
    pub pid: u32,
    pub command: String,
}

impl Requester {
    pub async fn of(pid: u32) -> Option<Requester> {
        let proc_dir = format!("/proc/{pid}");
        let process = fs::read_to_string(format!("{proc_dir}/comm")).await.ok()?;
        let arguments = fs::read(format!("{proc_dir}/cmdline"))
            .await
            .unwrap_or_default();
        let cgroup = fs::read_to_string(format!("{proc_dir}/cgroup"))
            .await
            .unwrap_or_default();
        let app = app_in(&cgroup);
        Some(Requester {
            app: app.as_ref().map(|app| app.name.clone()),
            icon: app.and_then(|app| app.icon),
            process: process.trim().to_string(),
            pid,
            command: command_line(&arguments),
        })
    }

    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "app": self.app, "icon": self.icon, "process": self.process,
            "pid": self.pid, "command": self.command,
        })
    }
}

fn app_in(cgroup: &str) -> Option<AskingApp> {
    if let Some(app) = app_unit(cgroup).and_then(installed_app) {
        return Some(AskingApp {
            id: None,
            name: app.name,
            icon: app.icon,
        });
    }
    is_inbox_daemon(cgroup).then(AskingApp::inbox)
}

fn units(cgroup: &str) -> impl Iterator<Item = &str> {
    cgroup
        .lines()
        .find_map(|line| line.strip_prefix("0::"))
        .unwrap_or_default()
        .rsplit('/')
}

fn is_inbox_daemon(cgroup: &str) -> bool {
    units(cgroup).any(|unit| unit.starts_with(INBOX_DAEMON_UNIT))
}

fn app_unit(cgroup: &str) -> Option<&str> {
    units(cgroup).find(|unit| {
        unit.starts_with(APP_UNIT_PREFIX)
            && APP_UNIT_SUFFIXES
                .iter()
                .any(|suffix| unit.ends_with(suffix))
    })
}

fn installed_app(unit: &str) -> Option<desktop::App> {
    let identifier = app_identifier(unit, &desktop::current_desktops())?;
    let apps = desktop::installed_apps();
    shorter_guesses(&identifier)
        .into_iter()
        .find_map(|guess| apps.app_for(guess))
}

fn command_line(arguments: &[u8]) -> String {
    String::from_utf8_lossy(arguments)
        .split(ARGUMENT_END)
        .filter(|argument| !argument.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_innermost_app_unit_names_the_app() {
        let cgroup = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-graphical.slice/app-Hyprland-zen-54c1beae.scope\n";
        assert_eq!(app_unit(cgroup), Some("app-Hyprland-zen-54c1beae.scope"));
        let service = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-mars\\x2dinbox.slice/mars-inbox.service\n";
        assert_eq!(app_unit(service), None);
        assert_eq!(app_unit("0::/system.slice/udisks2.service\n"), None);
    }

    #[test]
    fn what_an_inbox_daemon_runs_is_the_inboxs() {
        let daemon = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-mars\\x2dinbox.slice/mars-inbox@whatsapp.service\n";
        assert_eq!(app_in(daemon), Some(AskingApp::inbox()));
        assert_eq!(app_in("0::/system.slice/udisks2.service\n"), None);
    }

    #[test]
    fn arguments_join_with_spaces() {
        assert_eq!(
            command_line(b"pkexec\0pacman\0-Syu\0"),
            "pkexec pacman -Syu"
        );
        assert_eq!(command_line(b""), "");
    }
}
