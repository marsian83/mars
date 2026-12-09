use std::fmt::Write;

use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub(super) struct Undone {
    #[serde(default)]
    updated: String,
    pub(super) kept: String,
    #[serde(default)]
    waiting: Option<usize>,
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
    pub(super) fn words(&self, held: usize) -> (String, String) {
        let update = match day(&self.updated) {
            Some(day) => format!("The update of {day}"),
            None => "The last update".to_string(),
        };
        let mut body = format!(
            "{update} kept your computer from starting right. It was undone, and your computer is back to how it was before."
        );
        match held {
            0 => {}
            1 => body.push_str(" 1 package waits for a newer version."),
            n => write!(body, " {n} packages wait for a newer version.")
                .expect("writing to a String never fails"),
        }
        ("Your update was undone".to_string(), body)
    }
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
