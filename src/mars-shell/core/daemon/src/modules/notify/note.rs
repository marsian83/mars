use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::path::Path;
use std::time::Duration;

use thiserror::Error;

use super::code;
use super::origin::{Named, Origin, shortened};
use crate::modules::sounds;
use crate::util::desktop::{self, AppIndex};
use crate::util::file_uri;
use crate::util::py;

const COPY_ACTION: &str = "copy:";
const CODE_LENGTH: RangeInclusive<usize> = 4..=10;
pub(super) const LOW: i64 = 0;
pub(super) const NORMAL: i64 = 1;
pub(super) const CRITICAL: i64 = 2;
const APP_SEPARATOR: char = '\u{2063}';
const LOW_TIMEOUT: Duration = Duration::from_secs(4);
const NORMAL_TIMEOUT: Duration = Duration::from_secs(6);
const UNNAMED_APP: &str = "Notification";
pub(super) const DEFAULT_ACTION: &str = "default";
pub(super) const INLINE_REPLY_ACTION: &str = "inline-reply";
const REPLY_ERROR_HINT: &str = "x-mars-reply-error";
const APP_NAME_HINT: &str = "x-mars-app-name";
const NO_TOAST_HINT: &str = "x-mars-no-toast";
const POSTED_MS_HINT: &str = "x-mars-posted-ms";
const SYNC_HINTS: [&str; 3] = [
    "x-canonical-private-synchronous",
    "synchronous",
    "x-dunst-stack-tag",
];
const IMAGE_DATA_HINTS: [&str; 3] = ["image-data", "image_data", "icon_data"];
pub(super) const SUPPRESS_SOUND_HINT: &str = "suppress-sound";
const SOUND_FILE_HINT: &str = "sound-file";
const SOUND_NAME_HINT: &str = "sound-name";
const CATEGORY_HINT: &str = "category";
const CALL_CATEGORY: &str = "call.incoming";
const CHAT_CATEGORIES: [&str; 2] = ["im.received", "im"];
const NOTE_SOUND: &str = "message";
const CHAT_SOUND: &str = "message-new-instant";
const CRITICAL_SOUND: &str = "dialog-warning";

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Hint {
    Str(String),
    Int(i64),
    Bool(bool),
    Image(Image),
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Image {
    pub width: i32,
    pub height: i32,
    pub rowstride: i32,
    pub alpha: bool,
    pub bits: i32,
    pub channels: i32,
    pub data: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Call {
    pub app_name: String,
    pub replaces_id: u32,
    pub app_icon: String,
    pub summary: String,
    pub body: String,
    pub actions: Vec<String>,
    pub hints: HashMap<String, Hint>,
    pub timeout: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Picture {
    None,
    ExistingFile(String),
    Pixels(Image),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Sending { text: String },
    Sent,
    Failed { text: String, error: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sound {
    Silent,
    Event(String),
    File(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconWearer {
    App,
    NoApp,
}

#[derive(Clone, Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "a notification's own independent yes/no fields"
)]
pub struct Note {
    pub id: u32,
    pub app: String,
    pub app_for_others: Option<String>,
    pub app_id: String,
    pub theme_icon: String,
    pub icon_wearer: IconWearer,
    pub summary: String,
    pub body_as_sent: String,
    pub actions_but_default: Vec<(String, String)>,
    pub default: bool,
    pub urgency: i64,
    pub timeout: Option<Duration>,
    pub transient: bool,
    pub resident: bool,
    pub picture_file: Option<String>,
    pub code: Option<String>,
    pub posted_epoch_s: f64,
    pub no_toast: bool,
    pub reply: Option<Reply>,
    pub reply_error: Option<String>,
    pub sound: Sound,
    pub flashes: bool,
    pub answer_to: Option<String>,
    pub is_call: bool,
    pub origin: Origin,
}

#[derive(Debug, Error)]
pub(crate) enum NoteError {
    #[error("urgency {0:?} isn't a number")]
    UrgencyText(String),
    #[error("urgency isn't a number")]
    UrgencyType,
}

pub(super) struct Actions {
    pub(super) default: bool,
    pub(super) but_default: Vec<(String, String)>,
}

#[must_use]
pub(super) fn split_default(actions: Vec<(String, String)>) -> Actions {
    let default = actions.iter().any(|(key, _)| key == DEFAULT_ACTION);
    let but_default = actions
        .into_iter()
        .filter(|(key, _)| key != DEFAULT_ACTION)
        .collect();
    Actions {
        default,
        but_default,
    }
}

impl Note {
    #[must_use]
    pub(super) fn reply_label(&self) -> Option<&str> {
        self.actions_but_default
            .iter()
            .find(|(key, _)| key == INLINE_REPLY_ACTION)
            .map(|(_, label)| label.as_str())
    }
}

pub(super) struct Parsed {
    pub note: Note,
    pub picture: Picture,
}

#[must_use]
pub(super) fn default_timeout(urgency: i64) -> Option<Duration> {
    match urgency {
        LOW => Some(LOW_TIMEOUT),
        CRITICAL => None,
        _ => Some(NORMAL_TIMEOUT),
    }
}

impl Hint {
    fn as_str(&self) -> Option<&str> {
        match self {
            Hint::Str(s) => Some(s),
            _ => None,
        }
    }

    fn truthy(&self) -> bool {
        match self {
            Hint::Str(s) => !s.is_empty(),
            Hint::Int(i) => *i != 0,
            Hint::Bool(b) => *b,
            Hint::Image(_) | Hint::Other => true,
        }
    }
}

struct Names {
    app: String,
    app_id: String,
    inner_app: Option<String>,
    summary: String,
}

pub(super) fn parse(
    id: u32,
    mut call: Call,
    apps: &AppIndex,
    arrived_epoch_s: f64,
) -> Result<Parsed, NoteError> {
    let picture = picture(&mut call.hints, &call.app_icon);
    let hints = &call.hints;
    let entry = hints
        .get("desktop-entry")
        .and_then(Hint::as_str)
        .unwrap_or("");
    let app_info = apps.app_for(entry).or_else(|| apps.app_for(&call.app_name));
    let urgency = urgency(hints)?;
    let names = names(&call, entry, app_info.as_ref());
    let actions = split_default(action_pairs(&call.actions));
    let theme_icon = theme_icon(&call, app_info.as_ref());
    let named = Named {
        app_name: &call.app_name,
        installed: apps
            .entry_for(entry)
            .or_else(|| apps.entry_for(&call.app_name)),
        inner_app: names.inner_app.as_deref(),
        icon: &theme_icon,
    };
    let origin = Origin::of_call(hints, &named, urgency == CRITICAL);
    let note = Note {
        id,
        icon_wearer: icon_wearer(apps, &theme_icon),
        theme_icon,
        code: code_its_app_found(&actions.but_default)
            .or_else(|| code::one_time_code(&names.summary, &call.body)),
        app: names.app,
        app_for_others: hints
            .get(APP_NAME_HINT)
            .and_then(Hint::as_str)
            .map(shortened),
        app_id: names.app_id,
        summary: names.summary,
        body_as_sent: call.body,
        default: actions.default,
        actions_but_default: actions.but_default,
        urgency,
        timeout: match u64::try_from(call.timeout) {
            Ok(0) => None,
            Ok(ms) => Some(Duration::from_millis(ms)),
            Err(_) => default_timeout(urgency),
        },
        transient: hints.get("transient").is_some_and(Hint::truthy),
        resident: hints.get("resident").is_some_and(Hint::truthy),
        picture_file: None,
        posted_epoch_s: posted_epoch_s(hints, arrived_epoch_s),
        no_toast: hints.get(NO_TOAST_HINT).is_some_and(Hint::truthy),
        reply: None,
        reply_error: hints
            .get(REPLY_ERROR_HINT)
            .and_then(Hint::as_str)
            .map(String::from),
        sound: sound_of(hints, urgency),
        flashes: true,
        answer_to: None,
        is_call: hints.get(CATEGORY_HINT).and_then(Hint::as_str) == Some(CALL_CATEGORY),
        origin,
    };
    Ok(Parsed { note, picture })
}

#[expect(
    clippy::cast_precision_loss,
    reason = "an epoch in ms is far inside what an f64 holds exactly"
)]
fn posted_epoch_s(hints: &HashMap<String, Hint>, arrived_epoch_s: f64) -> f64 {
    match hints.get(POSTED_MS_HINT) {
        Some(Hint::Int(ms)) if *ms > 0 => (*ms as f64 / 1000.0).min(arrived_epoch_s),
        _ => arrived_epoch_s,
    }
}

#[must_use]
pub(super) fn sound_by_urgency(urgency: i64) -> Sound {
    let event = if urgency == CRITICAL {
        CRITICAL_SOUND
    } else {
        NOTE_SOUND
    };
    Sound::Event(event.into())
}

fn sound_of(hints: &HashMap<String, Hint>, urgency: i64) -> Sound {
    if hints.get(SUPPRESS_SOUND_HINT).is_some_and(Hint::truthy) {
        return Sound::Silent;
    }
    let text = |name: &str| {
        hints
            .get(name)
            .and_then(Hint::as_str)
            .filter(|text| !text.is_empty())
    };
    if let Some(file) = text(SOUND_FILE_HINT).filter(|file| Path::new(file).is_absolute()) {
        return Sound::File(file.to_string());
    }
    if let Some(name) = text(SOUND_NAME_HINT).filter(|name| sounds::is_event(name)) {
        return Sound::Event(name.to_string());
    }
    let chat = text(CATEGORY_HINT).is_some_and(|category| CHAT_CATEGORIES.contains(&category));
    if chat && urgency != CRITICAL {
        return Sound::Event(CHAT_SOUND.into());
    }
    sound_by_urgency(urgency)
}

fn is_path(icon: &str) -> bool {
    icon.starts_with('/') || icon.starts_with("file://")
}

pub(super) fn icon_wearer(apps: &AppIndex, icon: &str) -> IconWearer {
    if apps.has_icon(icon) {
        IconWearer::App
    } else {
        IconWearer::NoApp
    }
}

fn theme_icon(call: &Call, app_info: Option<&desktop::App>) -> String {
    if !call.app_icon.is_empty() && !is_path(&call.app_icon) {
        return call.app_icon.clone();
    }
    match image_path(&call.hints) {
        Some(named) if !named.is_empty() && !is_path(&named) => named,
        _ => app_info
            .and_then(|app| app.icon.clone())
            .unwrap_or_default(),
    }
}

fn urgency(hints: &HashMap<String, Hint>) -> Result<i64, NoteError> {
    match hints.get("urgency") {
        None => Ok(NORMAL),
        Some(Hint::Int(urgency)) => Ok(*urgency),
        Some(Hint::Bool(urgency)) => Ok(i64::from(*urgency)),
        Some(Hint::Str(text)) => text
            .trim()
            .parse()
            .map_err(|_| NoteError::UrgencyText(text.clone())),
        Some(_) => Err(NoteError::UrgencyType),
    }
}

fn names(call: &Call, entry: &str, app_info: Option<&desktop::App>) -> Names {
    let display_name = app_info.map(|app| app.display_name.clone());
    let app = match display_name.filter(|name| !name.is_empty()) {
        Some(name) => name,
        None if call.app_name.is_empty() => UNNAMED_APP.into(),
        None => call.app_name.clone(),
    };
    let app_id = if entry.is_empty() {
        call.app_name.clone()
    } else {
        entry.to_string()
    };
    if let Some((inner_app, summary)) = call.summary.split_once(APP_SEPARATOR) {
        let inner_app = py::strip(inner_app);
        if !inner_app.is_empty() {
            return Names {
                app: inner_app.to_string(),
                inner_app: Some(inner_app.to_string()),
                app_id: format!("{app_id}/{inner_app}"),
                summary: summary.to_string(),
            };
        }
    }
    Names {
        app,
        app_id,
        inner_app: None,
        summary: call.summary.clone(),
    }
}

fn code_its_app_found(actions: &[(String, String)]) -> Option<String> {
    actions
        .iter()
        .find_map(|(key, _)| key.strip_prefix(COPY_ACTION))
        .filter(|code| CODE_LENGTH.contains(&code.len()))
        .filter(|code| code.chars().all(|c| c.is_ascii_alphanumeric()))
        .map(String::from)
}

fn action_pairs(flat: &[String]) -> Vec<(String, String)> {
    flat.chunks_exact(2)
        .map(|pair| (pair[0].clone(), pair[1].clone()))
        .collect()
}

fn image_path(hints: &HashMap<String, Hint>) -> Option<String> {
    let first_set = hints
        .get("image-path")
        .filter(|hint| hint.truthy())
        .or_else(|| hints.get("image_path").filter(|hint| hint.truthy()));
    first_set.and_then(Hint::as_str).map(String::from)
}

fn picture(hints: &mut HashMap<String, Hint>, app_icon: &str) -> Picture {
    for key in IMAGE_DATA_HINTS {
        if matches!(hints.get(key), Some(Hint::Image(_)))
            && let Some(Hint::Image(image)) = hints.remove(key)
        {
            return Picture::Pixels(image);
        }
    }
    [image_path(hints), Some(app_icon.to_string())]
        .into_iter()
        .flatten()
        .filter_map(|named| local_file(&named))
        .find(|file| Path::new(file).is_file())
        .map_or(Picture::None, Picture::ExistingFile)
}

fn local_file(named: &str) -> Option<String> {
    if let Some(uri) = named.strip_prefix("file://") {
        return file_uri::path(uri);
    }
    named.starts_with('/').then(|| named.to_string())
}

#[must_use]
pub(super) fn sync_key(hints: &HashMap<String, Hint>) -> Option<String> {
    SYNC_HINTS
        .into_iter()
        .find_map(|name| match hints.get(name) {
            Some(Hint::Str(value)) if !value.is_empty() => Some(format!("{name}:{value}")),
            _ => None,
        })
}
