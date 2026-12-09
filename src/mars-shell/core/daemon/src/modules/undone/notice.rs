use std::fmt::Write;

use serde::Deserialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum NoticeKind {
    #[default]
    Rescued,
    Undid,
    NotUndone,
}

#[derive(Debug, Deserialize)]
pub(super) struct Undone {
    #[serde(default)]
    updated: String,
    pub(super) kept: String,
    #[serde(default)]
    pub(super) kind: NoticeKind,
    #[serde(default)]
    waiting: Option<usize>,
    #[serde(default)]
    count: Option<usize>,
    #[serde(default)]
    redo: bool,
}

impl Undone {
    #[must_use]
    pub(super) fn parse(text: &str) -> Option<Undone> {
        serde_json::from_str::<Undone>(text)
            .ok()
            .filter(|undone| !undone.kept.is_empty())
    }

    #[must_use]
    pub(super) fn is_new(&self, seen: Option<&str>) -> bool {
        seen.map(str::trim) != Some(self.kept.as_str())
    }

    #[must_use]
    pub(super) fn waiting(&self) -> Option<usize> {
        self.waiting
    }

    #[must_use]
    pub(super) fn holds_packages(&self) -> bool {
        self.kind != NoticeKind::NotUndone && !self.redo
    }

    #[must_use]
    pub(super) fn words(&self, held: usize) -> (String, String) {
        let (summary, mut body) = match self.kind {
            NoticeKind::Rescued => self.rescued_words(),
            NoticeKind::Undid => self.undid_words(),
            NoticeKind::NotUndone => not_undone_words(),
        };
        if self.holds_packages() {
            match held {
                0 => {}
                1 => body.push_str(" 1 package waits for a newer version."),
                n => write!(body, " {n} packages wait for a newer version.")
                    .expect("writing to a String never fails"),
            }
        }
        (summary, body)
    }

    fn rescued_words(&self) -> (String, String) {
        let update = match day(&self.updated) {
            Some(day) => format!("The update of {day}"),
            None => "The last update".to_string(),
        };
        (
            "Your update was undone".to_string(),
            format!(
                "{update} kept your computer from starting right. It was undone, and your computer is back to how it was before."
            ),
        )
    }

    fn undid_words(&self) -> (String, String) {
        let count = self.count.unwrap_or(1);
        let done = if self.redo { "redone" } else { "undone" };
        let summary = match count {
            1 => format!("The update was {done}"),
            n => format!("{n} updates were {done}"),
        };
        let body = if self.redo {
            "Apps and system settings are back to how they were before you undid it.".to_string()
        } else {
            "Apps and system settings are back to how they were. You can redo it in Update History."
                .to_string()
        };
        (summary, body)
    }
}

fn not_undone_words() -> (String, String) {
    (
        "Nothing was undone".to_string(),
        "Your computer didn't start the earlier system, so your updates are still there. You can try again in Update History."
            .to_string(),
    )
}

#[must_use]
pub(super) fn held_count(text: &str) -> usize {
    text.lines().filter(|line| !line.trim().is_empty()).count()
}

fn day(iso: &str) -> Option<String> {
    let local = iso.get(..19)?;
    let date: jiff::civil::DateTime = local.parse().ok()?;
    Some(date.strftime("%-d %B").to_string())
}
