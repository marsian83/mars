use std::collections::HashMap;
use std::env;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::sync::Mutex;
use tokio::sync::mpsc::UnboundedSender;

use super::tools::Kept;
use super::web_page::{self, Drawn, WebPage, Window};
use crate::module::Ctx;
use crate::util::{clipboard, xdg};

pub(super) const ANSWERED: &str = "capture.note_answered";
const APP: &str = "Screenshot";
const OPEN_ACTION: &str = "default";
const WHOLE_PAGE_ACTION: &str = "whole_page";
const FOLDER: &str = "screenshots";
const PNG: &str = "image/png";
const SOUND: &str = "screen-capture";

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Shot {
    path: PathBuf,
    kept: Kept,
    of: Option<Window>,
    drawn: Drawn,
}

impl Shot {
    #[must_use]
    pub(super) fn said(words: &[&str]) -> Option<Shot> {
        let ["taken", kept, path, window @ ..] = words else {
            return None;
        };
        let kept = match *kept {
            "saved" => Kept::InPictures,
            "copied" => Kept::OnlyInClipboard,
            _ => return None,
        };
        let path = PathBuf::from(path);
        path.is_absolute().then(|| Shot {
            path,
            kept,
            of: Window::said(window),
            drawn: Drawn::AllOfIt,
        })
    }

    fn note(&self, page_goes_on: bool) -> Value {
        let (summary, body) = match self.kept {
            Kept::InPictures => ("Screenshot saved", under_home(&self.path)),
            Kept::OnlyInClipboard => ("Screenshot copied", "In the clipboard".into()),
        };
        let body = match self.drawn {
            Drawn::AllOfIt => body,
            Drawn::ItsStart => format!("{body}\nOnly its start, as the page is very long"),
        };
        let mut actions = vec![[OPEN_ACTION, "Open"]];
        if page_goes_on {
            actions.push([WHOLE_PAGE_ACTION, "Full Page"]);
        }
        json!({
            "app": APP,
            "summary": summary,
            "body": body,
            "icon": self.path.to_string_lossy(),
            "suppress_sound": true,
            "flashes": false,
            "actions": actions,
            "answer_to": ANSWERED,
        })
    }
}

fn under_home(path: &Path) -> String {
    env::var_os("HOME")
        .and_then(|home| path.strip_prefix(home).ok())
        .map_or_else(
            || path.display().to_string(),
            |inside| format!("~/{}", inside.display()),
        )
}

struct Noted {
    path: PathBuf,
    kept: Kept,
    page: Option<WebPage>,
}

pub(super) struct Taken {
    shot: Shot,
    page: Option<WebPage>,
}

pub(super) struct ShotNotes {
    noted: HashMap<u64, Noted>,
    taken: UnboundedSender<Taken>,
    drawing: Arc<Mutex<()>>,
}

impl ShotNotes {
    #[must_use]
    pub(super) fn new(taken: UnboundedSender<Taken>) -> ShotNotes {
        ShotNotes {
            noted: HashMap::new(),
            taken,
            drawing: Arc::default(),
        }
    }

    pub(super) fn look_into(&self, ctx: &Ctx, shot: Shot) {
        let taken = self.taken.clone();
        ctx.spawn(async move {
            let page = match &shot.of {
                Some(window) => WebPage::longer_than_its_window(window).await,
                None => None,
            };
            taken.send(Taken { shot, page }).ok();
        });
    }

    pub(super) async fn post(&mut self, ctx: &Ctx, Taken { shot, page }: Taken) {
        if ctx.acting().is_err() {
            return log::info!(
                "capture (observing): would notify of {}",
                shot.path.display()
            );
        }
        match ctx.hub.ask("notify.post", shot.note(page.is_some())).await {
            Ok(Ok(posted)) => {
                if let Some(id) = posted["id"].as_u64() {
                    let Shot { path, kept, .. } = shot;
                    self.noted.insert(id, Noted { path, kept, page });
                }
            }
            Ok(Err(error)) => log::warn!("capture: telling of a screenshot: {}", error.msg),
            Err(_) => log::warn!("capture: telling of a screenshot: no answer"),
        }
    }

    pub(super) fn answered(&mut self, ctx: &Ctx, args: &Value) {
        let Some(noted) = args["id"].as_u64().and_then(|id| self.noted.remove(&id)) else {
            return;
        };
        match (args["key"].as_str(), noted.page) {
            (Some(OPEN_ACTION), _) => open(ctx, noted.path),
            (Some(WHOLE_PAGE_ACTION), Some(page)) => {
                let beside = noted.path.parent().map(Path::to_path_buf);
                self.take(ctx, page, beside.unwrap_or_else(pictures), noted.kept);
            }
            _ => {}
        }
    }

    pub(super) fn take_page(&self, ctx: &Ctx, page: WebPage) {
        self.take(ctx, page, pictures(), Kept::InPictures);
    }

    fn take(&self, ctx: &Ctx, page: WebPage, folder: PathBuf, kept: Kept) {
        let hub = ctx.hub.clone();
        let taken = self.taken.clone();
        let drawing = Arc::clone(&self.drawing);
        ctx.spawn(async move {
            let _turn = drawing.lock().await;
            match whole_page_in(&page, &folder).await {
                Ok((path, drawn)) => {
                    hub.tell("sounds", "sounds.play", json!({"event": SOUND}));
                    let shot = Shot {
                        path,
                        kept,
                        of: None,
                        drawn,
                    };
                    taken.send(Taken { shot, page: None }).ok();
                }
                Err(why) => {
                    hub.tell(
                        "notify",
                        "notify.post",
                        json!({"app": APP, "summary": "Couldn't take the full page", "body": why}),
                    );
                }
            }
        });
    }
}

fn pictures() -> PathBuf {
    xdg::user_dir_named("PICTURES")
        .unwrap_or_else(|| xdg::home().join("Pictures"))
        .join(FOLDER)
}

async fn whole_page_in(page: &WebPage, folder: &Path) -> Result<(PathBuf, Drawn), String> {
    let said = |error: std::io::Error| error.to_string();
    tokio::fs::create_dir_all(folder).await.map_err(said)?;
    let path = web_page::file_in(folder).await;
    let drawn = page.drawn_into(&path).await?;
    if let Err(error) = clipboard::copy_file(PNG, &path).await {
        log::warn!("capture: copying a full page: {error}");
    }
    Ok((path, drawn))
}

fn open(ctx: &Ctx, path: PathBuf) {
    let hub = ctx.hub.clone();
    ctx.spawn(async move {
        if tokio::fs::try_exists(&path).await.unwrap_or(false) {
            hub.tell(
                "spawn",
                "spawn.open",
                json!({"uri": path.to_string_lossy()}),
            );
        } else {
            hub.tell(
                "notify",
                "notify.post",
                json!({"app": APP, "summary": "Screenshot not found",
                       "body": "It was moved or deleted."}),
            );
        }
    });
}
