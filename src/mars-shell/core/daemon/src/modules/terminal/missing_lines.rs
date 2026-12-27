use std::future;
use std::path::PathBuf;
use std::pin::Pin;
use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};
use tokio::{task, time};

use super::own_files::{OwnFiles, Watched};
use super::own_ghostty::{Loaded, OwnGhostty};
use super::shell::Shell;
use super::{bash_file, ghostty_file};
use crate::modules::theme::rendering::theme_dir;
use crate::util::xdg;
use crate::util::zsh_setup::{Loads, ZSHRC, loads_our_setup};

const THEME_FILE: &str = "ghostty";
const A_SAVE_TAKES: Duration = Duration::from_millis(150);
const ZSH_SETUP: &str = "zsh/zshrc";
const NO_OWN_FONT: &str = "font-family =";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GhosttyLoads {
    More,
    TheSame,
}

type Looking = Pin<Box<dyn Future<Output = Found> + Send + Sync>>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
struct Missing {
    file: String,
    lines: Vec<Line>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
struct Line {
    text: String,
    does: Does,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Does {
    LoadsOurs,
    LetsGoOfTheFont,
    LetsGoOfTheCursor,
}

impl Does {
    fn with(self, text: String) -> Line {
        Line { text, does: self }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
struct Found {
    theme: Option<Missing>,
    terminal: Option<Missing>,
    bash: Option<Missing>,
    zsh: Option<Missing>,
}

impl Found {
    fn lines_for_ghostty(&self) -> usize {
        [&self.theme, &self.terminal, &self.bash]
            .into_iter()
            .flatten()
            .map(|missing| missing.lines.len())
            .sum()
    }
}

#[derive(Default)]
pub(super) struct MissingLines {
    last: Option<Found>,
    looking: Option<Looking>,
    watched: Option<Watched>,
}

impl MissingLines {
    pub(super) fn follow(&mut self, followed: bool) {
        self.watched = None;
        self.looking = None;
        if followed {
            self.look(Duration::ZERO);
        }
    }

    pub(super) fn published(&self) -> Option<Value> {
        self.last.as_ref().map(|found| json!(found))
    }

    pub(super) async fn changed(&mut self) -> GhosttyLoads {
        loop {
            tokio::select! {
                found = found_by(&mut self.looking) => {
                    self.looking = None;
                    let more = self.last.as_ref().is_some_and(|last| {
                        found.lines_for_ghostty() < last.lines_for_ghostty()
                    });
                    self.last = Some(found);
                    return if more { GhosttyLoads::More } else { GhosttyLoads::TheSame };
                }
                () = touched(self.watched.as_ref()) => self.look(A_SAVE_TAKES),
            }
        }
    }

    fn look(&mut self, after: Duration) {
        let files = OwnFiles::in_home();
        self.watched = Watched::start(&files);
        let last = self.last.clone();
        self.looking = Some(Box::pin(async move {
            time::sleep(after).await;
            looked(files, last).await
        }));
    }
}

async fn found_by(looking: &mut Option<Looking>) -> Found {
    match looking {
        Some(looking) => looking.await,
        None => future::pending().await,
    }
}

async fn touched(watched: Option<&Watched>) {
    match watched {
        Some(watched) => watched.touched().await,
        None => future::pending().await,
    }
}

async fn looked(files: OwnFiles, last: Option<Found>) -> Found {
    let (shell, ghostty) =
        in_the_background(move || (Shell::of_login(), OwnGhostty::read(&files))).await;
    let has_a_config = ghostty.is_some();
    let loaded = match ghostty {
        Some(ghostty) => ghostty.loaded().await,
        None => None,
    };
    let did_not_answer = has_a_config && loaded.is_none();
    let found = in_the_background(move || found(&shell, loaded.as_ref())).await;
    match last {
        Some(last) if did_not_answer => Found {
            zsh: found.zsh,
            ..last
        },
        _ => found,
    }
}

fn found(shell: &Shell, ghostty: Option<&Loaded>) -> Found {
    let missing = |name: &str, others: [Option<Line>; 2]| {
        let ghostty = ghostty?;
        let file = theme_dir().join(name);
        if ghostty.has(&file) {
            return None;
        }
        let [before, after] = others;
        let ours = Does::LoadsOurs.with(format!("config-file = ?{}", xdg::tilde(&file)));
        Some(Missing {
            file: xdg::tilde(&ghostty.config),
            lines: [before, Some(ours), after].into_iter().flatten().collect(),
        })
    };
    let font = ghostty
        .is_some_and(|ghostty| ghostty.own_font)
        .then(|| Does::LetsGoOfTheFont.with(NO_OWN_FONT.to_string()));
    let cursor = ghostty
        .and_then(|ghostty| ghostty.line_for_our_cursor.clone())
        .map(|line| Does::LetsGoOfTheCursor.with(line));
    let bash = matches!(shell, Shell::Bash);
    Found {
        theme: missing(THEME_FILE, [font, None]),
        terminal: missing(ghostty_file::FILE_NAME, [None, cursor]),
        bash: bash
            .then(|| missing(bash_file::GHOSTTY_FILE_NAME, [None, None]))
            .flatten(),
        zsh: missing_in_zsh(shell),
    }
}

fn missing_in_zsh(shell: &Shell) -> Option<Missing> {
    let home = xdg::home();
    let missing = matches!(shell, Shell::Zsh) && loads_our_setup(&home) == Loads::No;
    missing.then(|| Missing {
        file: xdg::tilde(&home.join(ZSHRC)),
        lines: vec![Does::LoadsOurs.with(format!("source {}", xdg::tilde(&our_zsh_setup())))],
    })
}

fn our_zsh_setup() -> PathBuf {
    mars_prefix::share().join(ZSH_SETUP)
}

async fn in_the_background<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    task::spawn_blocking(work)
        .await
        .expect("reading the person's files doesn't panic")
}
