use std::path::Path;
use std::path::PathBuf;

use serde_json::Value;
use serde_json::json;

use super::standing::Standing;

pub(super) struct Row {
    pub(super) folder: PathBuf,
    pub(super) on: bool,
    pub(super) standing: Standing,
    pub(super) from_afar: usize,
}

impl Standing {
    fn words(self) -> &'static str {
        match self {
            Standing::Off => "Off",
            Standing::RunByHand => "Running in a terminal",
            Standing::SignedOut | Standing::NotAllowed => "Paused",
            Standing::Untrusted => "Not trusted yet",
            Standing::Offline => "Waiting for internet",
            Standing::Starting => "Starting",
            Standing::TryingAgain => "Trying again",
            Standing::Ready => "Ready",
        }
    }
}

struct Line {
    sub: String,
    tone: &'static str,
}

fn line(sub: impl Into<String>, tone: &'static str) -> Line {
    Line {
        sub: sub.into(),
        tone,
    }
}

fn sub(row: &Row) -> String {
    let words = row.standing.words();
    if row.from_afar == 0 {
        return words.into();
    }
    format!("{words} · {} running", row.from_afar)
}

fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}

fn summary(rows: &[Row]) -> Line {
    let any = |standing: Standing| rows.iter().find(|row| row.standing == standing);
    if rows.is_empty() {
        return line("No folders yet", "");
    }
    if any(Standing::SignedOut).is_some() {
        return line("Sign in to use it", "attention");
    }
    if any(Standing::NotAllowed).is_some() {
        return line("Not allowed yet", "");
    }
    if let Some(row) = any(Standing::Untrusted) {
        return line(
            format!("{} isn't trusted yet", name(&row.folder)),
            "attention",
        );
    }
    if any(Standing::Offline).is_some() {
        return line("Waiting for internet", "");
    }
    let on = rows
        .iter()
        .filter(|row| row.standing != Standing::Off)
        .count();
    if on == 0 {
        line("Off", "")
    } else {
        line(format!("On in {on} folder{}", plural(on)), "")
    }
}

fn notice(rows: &[Row]) -> Value {
    let any = |standing: Standing| rows.iter().any(|row| row.standing == standing);
    if any(Standing::SignedOut) {
        json!({"title": "Signed out of Claude", "sub": "Sign in to use Remote Control",
            "button": "Sign in", "call": "sign_in"})
    } else if any(Standing::NotAllowed) {
        json!({"title": "Allow Remote Control", "sub": "Claude asks you once, in a terminal",
            "button": "Allow…", "call": "remote_allow"})
    } else {
        Value::Null
    }
}

fn name(folder: &Path) -> String {
    folder
        .file_name()
        .unwrap_or(folder.as_os_str())
        .to_string_lossy()
        .into_owned()
}

fn title(row: &Row, rows: &[Row]) -> String {
    let own = name(&row.folder);
    let shared = rows
        .iter()
        .filter(|other| name(&other.folder) == own)
        .count()
        > 1;
    match row.folder.parent().filter(|_| shared) {
        Some(parent) => format!("{}/{own}", name(parent)),
        None => own,
    }
}

fn tip(row: &Row, home: &Path) -> String {
    let place = match row.folder.strip_prefix(home) {
        Ok(inside) => format!("~/{}", inside.display()),
        Err(_) => row.folder.display().to_string(),
    };
    if row.from_afar == 0 || row.standing != Standing::Ready {
        return place;
    }
    let count = row.from_afar;
    format!(
        "{place}\nTurning this off ends {count} session{} started from the Claude app",
        plural(count)
    )
}

#[must_use]
pub(super) fn topic(rows: &[Row], home: &Path) -> Value {
    let summary = summary(rows);
    let folders: Vec<Value> = rows
        .iter()
        .map(|row| {
            let standing = row.standing;
            json!({
                "folder": row.folder.to_string_lossy(),
                "title": title(row, rows),
                "tip": tip(row, home),
                "sub": sub(row),
                "tone": if standing == Standing::Untrusted { "attention" } else { "" },
                "ready": standing == Standing::Ready,
                "on": row.on,
                "switches": !matches!(standing, Standing::RunByHand | Standing::Untrusted),
                "trusts": standing == Standing::Untrusted,
            })
        })
        .collect();
    json!({
        "installed": true,
        "sub": summary.sub,
        "tone": summary.tone,
        "signed_out": rows.iter().any(|row| row.standing == Standing::SignedOut),
        "notice": notice(rows),
        "folders": folders,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(folder: &str, standing: Standing) -> Row {
        Row {
            folder: folder.into(),
            on: standing != Standing::Off,
            standing,
            from_afar: 0,
        }
    }

    fn summed_up(rows: &[Row]) -> Value {
        topic(rows, Path::new("/home/alice"))["sub"].clone()
    }

    #[test]
    fn the_line_counts_folders_or_names_what_stands_in_the_way() {
        let ready = || row("/home/alice/site", Standing::Ready);
        assert_eq!(summed_up(&[]), "No folders yet");
        assert_eq!(summed_up(&[ready()]), "On in 1 folder");
        let by_hand = row("/home/alice/dotfiles", Standing::RunByHand);
        assert_eq!(summed_up(&[ready(), by_hand]), "On in 2 folders");
        assert_eq!(summed_up(&[row("/home/alice/site", Standing::Off)]), "Off");
        let untrusted = row("/home/alice/recipes", Standing::Untrusted);
        assert_eq!(
            summed_up(&[ready(), untrusted]),
            "recipes isn't trusted yet"
        );
        let signed_out = row("/home/alice/site", Standing::SignedOut);
        assert_eq!(summed_up(&[signed_out]), "Sign in to use it");
    }

    #[test]
    fn a_folder_counts_its_chats_from_the_app_while_they_run() {
        let mut site = row("/home/alice/site", Standing::Ready);
        assert_eq!(sub(&site), "Ready");
        site.from_afar = 2;
        assert_eq!(sub(&site), "Ready · 2 running");
    }

    #[test]
    fn folders_with_one_name_say_where_they_are() {
        let rows = [
            row("/home/alice/work/site", Standing::Ready),
            row("/home/alice/play/site", Standing::Ready),
            row("/home/alice/recipes", Standing::Ready),
        ];
        let topic = topic(&rows, Path::new("/home/alice"));
        assert_eq!(topic["folders"][0]["title"], "work/site");
        assert_eq!(topic["folders"][1]["title"], "play/site");
        assert_eq!(topic["folders"][2]["title"], "recipes");
        assert_eq!(topic["folders"][2]["tip"], "~/recipes");
    }
}
