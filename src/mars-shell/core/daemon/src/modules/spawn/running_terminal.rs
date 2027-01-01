use std::path::PathBuf;

use super::request::{BusLaunch, Program, Request};
use crate::modules::handlers;
use crate::util::activatable_app::{ActivatableApp, Activation};
use crate::util::app_scope::Intent;
use crate::util::desktop::AppIndex;
use crate::util::xdg;

const WORKING_DIRECTORY: &str = "--working-directory=";
const RUNS: &str = "-e";

struct TerminalRun {
    terminal: String,
    commands: Vec<Vec<String>>,
    folder: Option<PathBuf>,
}

pub(super) async fn running_terminal_launches(
    request: &Request,
    apps: &AppIndex,
) -> Option<Vec<BusLaunch>> {
    let run = terminal_run(request, apps).await?;
    let app = ActivatableApp::of(apps.entry(&run.terminal)?)?;
    let folder = run.folder.unwrap_or_else(xdg::home);
    let working_directory = format!("{WORKING_DIRECTORY}{}", folder.to_str()?);
    let launches = run
        .commands
        .into_iter()
        .map(|command| BusLaunch {
            desktop_id: run.terminal.clone(),
            app: app.clone(),
            activation: Activation::RunCommand(
                [working_directory.clone(), RUNS.to_string()]
                    .into_iter()
                    .chain(command)
                    .collect(),
            ),
            intent: Some(Intent::NewWindow),
            from: request.from,
            place: request.place.clone(),
        })
        .collect();
    Some(launches)
}

async fn terminal_run(request: &Request, apps: &AppIndex) -> Option<TerminalRun> {
    match &request.program {
        Program::Terminal {
            folder,
            command,
            chosen: Some(chosen),
        } if !command.is_empty() => Some(TerminalRun {
            terminal: chosen.clone(),
            commands: vec![command.clone()],
            folder: folder.clone().or_else(|| request.cwd.clone()),
        }),
        Program::Entry {
            id, action, files, ..
        } => {
            let entry = apps.entry(id).filter(|entry| entry.terminal)?;
            let commands = entry.command_lines(action.as_deref(), files).ok()?;
            let (terminal, _action) = tokio::task::spawn_blocking(handlers::chosen_terminal)
                .await
                .ok()
                .flatten()?;
            Some(TerminalRun {
                terminal,
                commands,
                folder: entry.working_dir.clone().or_else(|| request.cwd.clone()),
            })
        }
        Program::Terminal { .. } | Program::Command { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    use super::*;
    use crate::util::desktop::Entry;

    fn terminal(id: &str, dbus_activatable: bool) -> Entry {
        Entry {
            id: id.into(),
            name: "Term".into(),
            exec: "term".into(),
            dbus_activatable,
            ..Entry::default()
        }
    }

    fn in_terminal(chosen: &str, folder: Option<&str>, cwd: Option<&str>) -> Request {
        Request {
            program: Program::Terminal {
                folder: folder.map(PathBuf::from),
                command: vec!["btop".into()],
                chosen: Some(chosen.into()),
            },
            cwd: cwd.map(PathBuf::from),
            token: None,
            from: None,
            place: None,
        }
    }

    #[tokio::test]
    async fn a_folder_whose_name_is_not_text_keeps_a_command_off_the_bus() {
        let apps = AppIndex::of(&[terminal("org.example.Term.desktop", true)]);
        let in_such_a_folder = Request {
            cwd: Some(PathBuf::from(OsStr::from_bytes(b"/tmp/caf\xe9"))),
            ..in_terminal("org.example.Term.desktop", None, None)
        };
        assert_eq!(
            running_terminal_launches(&in_such_a_folder, &apps).await,
            None
        );
    }

    #[tokio::test]
    async fn a_command_goes_to_a_terminal_on_the_bus_in_its_folder() {
        let apps = AppIndex::of(&[
            terminal("org.example.Term.desktop", true),
            terminal("foot.desktop", false),
        ]);
        let launches = running_terminal_launches(
            &in_terminal(
                "org.example.Term.desktop",
                Some("/tmp/project"),
                Some("/srv"),
            ),
            &apps,
        )
        .await
        .unwrap();
        assert_eq!(launches.len(), 1);
        assert_eq!(launches[0].desktop_id, "org.example.Term.desktop");
        assert_eq!(launches[0].intent, Some(Intent::NewWindow));
        assert_eq!(
            launches[0].activation,
            Activation::RunCommand(vec![
                "--working-directory=/tmp/project".into(),
                "-e".into(),
                "btop".into()
            ])
        );
        let in_cwd = running_terminal_launches(
            &in_terminal("org.example.Term.desktop", None, Some("/srv")),
            &apps,
        )
        .await
        .unwrap();
        assert_eq!(
            in_cwd[0].activation,
            Activation::RunCommand(vec![
                "--working-directory=/srv".into(),
                "-e".into(),
                "btop".into()
            ])
        );
        let in_home =
            running_terminal_launches(&in_terminal("org.example.Term.desktop", None, None), &apps)
                .await
                .unwrap();
        let Activation::RunCommand(argv) = &in_home[0].activation else {
            panic!("{:?} runs no command", in_home[0].activation);
        };
        assert_eq!(
            argv[0],
            format!("{WORKING_DIRECTORY}{}", Path::new(&xdg::home()).display())
        );
        for not_on_the_bus in ["foot.desktop", "nothing.desktop"] {
            assert_eq!(
                running_terminal_launches(&in_terminal(not_on_the_bus, None, None), &apps).await,
                None,
                "{not_on_the_bus}"
            );
        }
    }
}
