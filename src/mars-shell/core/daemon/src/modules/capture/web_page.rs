use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use crate::util::browser_sites::{Browser, ask_browser, ask_browser_within};
use crate::util::file_uri::uri_of_path;

const DRAWN_WITHIN: Duration = Duration::from_mins(1);
const UNANSWERED: &str = "The browser didn't answer";

#[derive(Clone, Debug)]
pub(super) struct WebPage {
    browser: Browser,
    number: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Window {
    pid: u32,
    title_as_in_a_url: String,
    point: String,
}

impl Window {
    #[must_use]
    pub(super) fn said(words: &[&str]) -> Option<Window> {
        let (pid, title, point) = match words {
            [pid, title] => (pid, title, ""),
            [pid, title, point] => (pid, title, *point),
            _ => return None,
        };
        Some(Window {
            pid: pid.parse().ok()?,
            title_as_in_a_url: (*title).to_string(),
            point: point.to_string(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Drawn {
    AllOfIt,
    ItsStart,
}

impl WebPage {
    pub(super) async fn of(browser: u32, number: u64) -> Option<WebPage> {
        let browser = Browser::of_process(browser).await?;
        Some(WebPage { browser, number })
    }

    pub(super) async fn longer_than_its_window(window: &Window) -> Option<WebPage> {
        let browser = Browser::of_process(window.pid).await?;
        let asked = format!("long-page {} {}", window.title_as_in_a_url, window.point);
        let number = ask_browser::<Value>(&browser, &asked).await?["page"].as_u64()?;
        Some(WebPage { browser, number })
    }

    pub(super) async fn drawn_into(&self, file: &Path) -> Result<Drawn, String> {
        let asked = format!("whole-page {} {}", self.number, uri_of_path(file));
        let drawn: Value = ask_browser_within(&self.browser, &asked, DRAWN_WITHIN)
            .await
            .ok_or(UNANSWERED)?;
        if drawn["ok"] == true {
            Ok(if drawn["isCut"] == true {
                Drawn::ItsStart
            } else {
                Drawn::AllOfIt
            })
        } else {
            Err(drawn["why"].as_str().unwrap_or(UNANSWERED).into())
        }
    }
}

pub(super) async fn file_in(folder: &Path) -> PathBuf {
    let stamp = jiff::Zoned::now().strftime("%Y-%m-%d-%H%M%S").to_string();
    let mut file = folder.join(format!("{stamp}_screenshot.png"));
    let mut others = 1;
    while tokio::fs::try_exists(&file).await.unwrap_or(false) {
        others += 1;
        file = folder.join(format!("{stamp}_screenshot-{others}.png"));
    }
    file
}
