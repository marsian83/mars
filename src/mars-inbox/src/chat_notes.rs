use crate::lock::lock;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::Result;
use log::error;

use crate::bus::{Backend, Bus};
use crate::notify::{self, Notification, Outcome};

const MARK_READ: &str = "mark-read";
const REPLY: &str = "reply";
const DEFAULT: &str = "default";
const COPY: &str = "copy:";
const LINES: usize = 4;
const CODE_WORDS: [&str; 12] = [
    "otp",
    "code",
    "passcode",
    "password",
    "verification",
    "verify",
    "one-time",
    "one time",
    "2fa",
    "login",
    "sign in",
    "sign-in",
];
const NAMES_OF_A_CODE: [&str; 6] = ["code", "otp", "passcode", "one-time", "one time", "2fa"];
const OTHER_CODES: [&str; 14] = [
    "zip", "postal", "promo", "coupon", "discount", "voucher", "referral", "tracking", "order",
    "qr", "source", "area", "country", "gift",
];
const LINES_TO_ITS_CODE: usize = 3;
const LONGEST_CODE_LINE: usize = 200;
const MONEY_MARKS: [&str; 7] = ["₹", "rs", "rs.", "inr", "$", "€", "£"];

pub(crate) fn code_in_a_mail(subject: &str, text: &str) -> Option<String> {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let in_its_words = |line: &str| names_a_code(line).then(|| first_code_number(line))?;
    let is_announced = |at: usize| {
        names_a_code(subject)
            || lines[at.saturating_sub(LINES_TO_ITS_CODE)..at]
                .iter()
                .any(|line| names_a_code(line))
    };
    in_its_words(subject)
        .or_else(|| {
            lines
                .iter()
                .enumerate()
                .find_map(|(at, line)| number_alone(line).filter(|_| is_announced(at)))
        })
        .or_else(|| lines.iter().find_map(|line| in_its_words(line)))
}

fn number_alone(line: &str) -> Option<String> {
    let digits = line.chars().filter(char::is_ascii_digit).count();
    let is_number = line
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, ' ' | '-'));
    first_code_number(line).filter(|code| is_number && code.len() == digits)
}

fn names_a_code(text: &str) -> bool {
    let lower = text.to_lowercase();
    text.chars().count() <= LONGEST_CODE_LINE
        && (is_pin_word(text) || has_word_of(&NAMES_OF_A_CODE, &lower))
        && !has_word_of(&OTHER_CODES, &lower)
}

pub(crate) fn one_time_code(text: &str) -> Option<String> {
    if !says_code(text) {
        return None;
    }
    first_code_number(text)
}

fn says_code(text: &str) -> bool {
    is_pin_word(text) || has_word_of(&CODE_WORDS, &text.to_lowercase())
}

fn is_pin_word(text: &str) -> bool {
    text.match_indices("PIN").any(|(at, _)| {
        !text[..at]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
            && !text[at + 3..]
                .chars()
                .next()
                .is_some_and(char::is_alphanumeric)
    })
}

fn has_word_of(words: &[&str], lower: &str) -> bool {
    words.iter().any(|word| {
        lower.match_indices(word).any(|(at, _)| {
            let before = lower[..at].chars().next_back();
            let after = lower[at + word.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
    })
}

fn first_code_number(text: &str) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if !starts_whole_number(&chars, i) {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && chars[i].is_ascii_digit() {
            i += 1;
        }
        let mut digits: String = chars[start..i].iter().collect();
        if has_second_group(&chars, i, &digits) {
            digits.extend(&chars[i + 1..i + 4]);
            i += 4;
        }
        if !ends_a_4_to_8_digit_code(&chars, i, &digits) {
            continue;
        }
        if !is_amount_or_year(&chars, start, &digits) {
            return Some(digits);
        }
    }
    None
}

fn starts_whole_number(chars: &[char], i: usize) -> bool {
    let after_decimal_point =
        i > 1 && matches!(chars[i - 1], '.' | ',') && chars[i - 2].is_ascii_digit();
    chars[i].is_ascii_digit() && !(i > 0 && chars[i - 1].is_alphanumeric()) && !after_decimal_point
}

fn has_second_group(chars: &[char], end: usize, digits: &str) -> bool {
    digits.len() == 3
        && end + 3 < chars.len()
        && (chars[end] == ' ' || chars[end] == '-')
        && chars[end + 1..]
            .iter()
            .take(3)
            .filter(|c| c.is_ascii_digit())
            .count()
            == 3
        && !chars.get(end + 4).is_some_and(|c| c.is_alphanumeric())
}

fn ends_a_4_to_8_digit_code(chars: &[char], end: usize, digits: &str) -> bool {
    let decimal = matches!(chars.get(end), Some('.' | ','))
        && chars.get(end + 1).is_some_and(char::is_ascii_digit);
    !(chars.get(end).is_some_and(|c| c.is_alphanumeric())
        || decimal
        || !(4..=8).contains(&digits.len()))
}

fn is_amount_or_year(chars: &[char], start: usize, digits: &str) -> bool {
    let before: String = chars[start.saturating_sub(5)..start]
        .iter()
        .collect::<String>()
        .to_lowercase();
    let money = MONEY_MARKS
        .iter()
        .any(|mark| before.trim_end().ends_with(mark));
    let year = digits.len() == 4 && (digits.starts_with("19") || digits.starts_with("20"));
    money || year
}

pub(crate) struct Line {
    pub(crate) text: String,
    pub(crate) code: Option<String>,
}

struct Note {
    id: u32,
    title: String,
    picture: Option<PathBuf>,
    lines: Vec<String>,
    code: Option<String>,
    read: Arc<AtomicBool>,
}

pub(crate) struct Notes {
    app: &'static str,
    icon: &'static str,
    by_chat: Mutex<HashMap<String, Note>>,
    posting: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl Notes {
    pub(crate) fn new(app: &'static str, icon: &'static str) -> Self {
        Self {
            app,
            icon,
            by_chat: Mutex::default(),
            posting: Mutex::default(),
        }
    }

    pub(crate) async fn show(&self, chat: &str, title: &str, line: String, picture: Option<&Path>) {
        let code = one_time_code(&line);
        self.show_line(chat, title, Line { text: line, code }, picture)
            .await;
    }

    pub(crate) async fn show_line(
        &self,
        chat: &str,
        title: &str,
        line: Line,
        picture: Option<&Path>,
    ) {
        {
            let mut notes = lock(&self.by_chat);
            let note = notes.entry(chat.to_string()).or_insert(Note {
                id: 0,
                title: String::new(),
                picture: None,
                lines: Vec::new(),
                code: None,
                read: Arc::default(),
            });
            note.title = title.to_string();
            note.picture = picture.map(Path::to_path_buf);
            note.lines.push(line.text);
            note.code = line.code;
            if note.lines.len() > LINES {
                let extra = note.lines.len() - LINES;
                note.lines.drain(..extra);
            }
        }
        self.post(chat, None).await;
    }

    async fn reply_failed(&self, chat: &str, error: &str) {
        if !lock(&self.by_chat).contains_key(chat) {
            error!("a reply that didn't go, to a chat whose notification is gone: {error}");
            return;
        }
        self.post(chat, Some(error)).await;
    }

    async fn post(&self, chat: &str, reply_error: Option<&str>) {
        let turn = Arc::clone(lock(&self.posting).entry(chat.to_string()).or_default());
        let _turn = turn.lock().await;
        let Some((replaces, title, picture, body, code, read)) =
            lock(&self.by_chat).get(chat).map(|note| {
                (
                    note.id,
                    note.title.clone(),
                    note.picture.clone(),
                    note.lines.join("\n"),
                    note.code.clone(),
                    Arc::clone(&note.read),
                )
            })
        else {
            return;
        };
        let reply = if notify::replies_inline().await {
            notify::INLINE_REPLY
        } else {
            REPLY
        };
        let mut actions: Vec<(String, String)> = vec![
            (DEFAULT.into(), "Open".into()),
            (reply.into(), "Reply".into()),
            (MARK_READ.into(), "Mark as read".into()),
        ];
        if let Some(code) = code {
            actions.insert(1, (format!("{COPY}{code}"), format!("Copy {code}")));
        }
        let sent = notify::send(Notification {
            app: self.app,
            icon: self.icon,
            title: &title,
            body: &body,
            image: picture.as_deref(),
            actions: &actions
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect::<Vec<_>>(),
            replaces,
            category: "im.received",
            reply_error,
            ..Default::default()
        })
        .await;
        match sent {
            Ok(id) => {
                if !self.keeps(chat, id, &read) {
                    notify::close(id).await;
                }
            }
            Err(e) => error!("notification: {e}"),
        }
    }

    fn keeps(&self, chat: &str, id: u32, read: &AtomicBool) -> bool {
        match lock(&self.by_chat).get_mut(chat) {
            Some(note) => {
                note.id = id;
                true
            }
            None => !read.load(Ordering::Relaxed),
        }
    }

    pub(crate) async fn forget(&self, chat: &str) {
        let note = lock(&self.by_chat)
            .remove(chat)
            .inspect(|note| note.read.store(true, Ordering::Relaxed));
        if let Some(note) = note
            && note.id != 0
        {
            notify::close(note.id).await;
        }
    }

    pub(crate) fn chat_of(&self, id: u32) -> Option<String> {
        let notes = lock(&self.by_chat);
        notes
            .iter()
            .find(|(_, note)| note.id == id)
            .map(|(chat, _)| chat.clone())
    }

    fn closed(&self, id: u32) {
        lock(&self.by_chat).retain(|_, note| note.id != id);
    }

    fn all_gone(&self) {
        lock(&self.by_chat).clear();
    }
}

async fn reply(service: &impl Backend, chat: &str, text: &str) -> Result<()> {
    service.send_text(chat, text, "", true).await?;
    if let Err(e) = service.mark_read(chat).await {
        error!("marking read: {e}");
    }
    Ok(())
}

pub(crate) async fn on_outcome(
    service: &impl Backend,
    notes: &Notes,
    bus: Option<&Bus>,
    outcome: Outcome,
) {
    match outcome {
        Outcome::Action(id, key) => {
            if let Some(chat) = notes.chat_of(id) {
                press(service, bus, &chat, &key).await;
            }
        }
        Outcome::Replied(id, text) => {
            let Some(chat) = notes.chat_of(id) else {
                return;
            };
            match reply(service, &chat, &text).await {
                Ok(()) => notes.forget(&chat).await,
                Err(e) => notes.reply_failed(&chat, &format!("Not sent: {e}")).await,
            }
        }
        Outcome::Closed(id) => notes.closed(id),
        Outcome::ServerChanged => notes.all_gone(),
    }
}

fn copy_secret(code: &str) -> std::io::Result<()> {
    let mut copying = Command::new("wl-copy")
        .arg("--sensitive")
        .stdin(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = copying.stdin.take() {
        stdin.write_all(code.as_bytes())?;
    }
    copying.wait().map(drop)
}

async fn press(service: &impl Backend, bus: Option<&Bus>, chat: &str, key: &str) {
    match key {
        MARK_READ => {
            if let Err(e) = service.mark_read(chat).await {
                error!("marking read: {e}");
            }
        }
        copy if copy.starts_with(COPY) => {
            if let Err(e) = copy_secret(&copy[COPY.len()..]) {
                error!("copying a code: {e}");
            }
        }
        REPLY | DEFAULT => {
            if let Some(bus) = bus {
                bus.open(chat).await;
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests;
