use crate::lock::lock;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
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
const MONEY_MARKS: [&str; 7] = ["₹", "rs", "rs.", "inr", "$", "€", "£"];

pub(crate) fn one_time_code(text: &str) -> Option<String> {
    if !says_code(text) {
        return None;
    }
    first_code_number(text)
}

fn says_code(text: &str) -> bool {
    is_pin_word(text) || has_code_word(&text.to_lowercase())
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

fn has_code_word(lower: &str) -> bool {
    CODE_WORDS.iter().any(|word| {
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

struct Note {
    id: u32,
    title: String,
    picture: Option<PathBuf>,
    lines: Vec<String>,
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
        {
            let mut notes = lock(&self.by_chat);
            let note = notes.entry(chat.to_string()).or_insert(Note {
                id: 0,
                title: String::new(),
                picture: None,
                lines: Vec::new(),
            });
            note.title = title.to_string();
            note.picture = picture.map(Path::to_path_buf);
            note.lines.push(line);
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
        let Some((replaces, title, picture, body)) = lock(&self.by_chat).get(chat).map(|note| {
            (
                note.id,
                note.title.clone(),
                note.picture.clone(),
                note.lines.join("\n"),
            )
        }) else {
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
        if let Some(code) = body.lines().last().and_then(one_time_code) {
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
                if let Some(note) = lock(&self.by_chat).get_mut(chat) {
                    note.id = id;
                }
            }
            Err(e) => error!("notification: {e}"),
        }
    }

    pub(crate) async fn forget(&self, chat: &str) {
        let note = lock(&self.by_chat).remove(chat);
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

async fn press(service: &impl Backend, bus: Option<&Bus>, chat: &str, key: &str) {
    match key {
        MARK_READ => {
            if let Err(e) = service.mark_read(chat).await {
                error!("marking read: {e}");
            }
        }
        copy if copy.starts_with(COPY) => {
            let code = copy[COPY.len()..].to_string();
            std::process::Command::new("wl-copy")
                .arg("--")
                .arg(code)
                .status()
                .ok();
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
mod tests {
    use std::sync::Mutex;

    use anyhow::bail;

    use super::{Note, Notes, one_time_code, reply};
    use crate::bus::{Backend, Reply};

    #[derive(Default)]
    struct Service {
        refuses: bool,
        did: Mutex<Vec<String>>,
    }

    impl Service {
        fn did(&self, what: String) {
            self.did.lock().unwrap().push(what);
        }
    }

    impl Backend for Service {
        fn send<'a>(&'a self, _: &'a str, _: &'a str, _: &'a str) -> Reply<'a, String> {
            Box::pin(async { bail!("only send_text is expected") })
        }
        fn send_text<'a>(
            &'a self,
            chat: &'a str,
            text: &'a str,
            reply_to: &'a str,
            preview: bool,
        ) -> Reply<'a, String> {
            Box::pin(async move {
                self.did(format!(
                    "send_text {chat} {text:?} reply_to={reply_to:?} preview={preview}"
                ));
                if self.refuses {
                    bail!("not connected");
                }
                Ok("sent-1".into())
            })
        }
        fn send_file<'a>(&'a self, _: &'a str, _: &'a str, _: &'a str) -> Reply<'a, String> {
            Box::pin(async { bail!("unexpected") })
        }
        fn mark_read<'a>(&'a self, chat: &'a str) -> Reply<'a, ()> {
            Box::pin(async move {
                self.did(format!("mark_read {chat}"));
                Ok(())
            })
        }
        fn picture(&self, _: &str) -> String {
            String::new()
        }
        fn media<'a>(&'a self, _: &'a str, _: &'a str) -> Reply<'a, String> {
            Box::pin(async { bail!("unexpected") })
        }
        fn viewing(&self, _: &str) {}
        fn more_history<'a>(&'a self, _: &'a str) -> Reply<'a, ()> {
            Box::pin(async { Ok(()) })
        }
        fn logout(&self) -> Reply<'_, ()> {
            Box::pin(async { bail!("unexpected") })
        }
    }

    fn notes_of(chats: &[(&str, u32)]) -> Notes {
        let notes = Notes::new("Chat", "chat");
        for (chat, id) in chats {
            let note = Note {
                id: *id,
                title: String::new(),
                picture: None,
                lines: vec!["a made-up line".into()],
            };
            notes
                .by_chat
                .lock()
                .unwrap()
                .insert((*chat).to_string(), note);
        }
        notes
    }

    #[tokio::test]
    async fn a_reply_goes_to_its_notifications_chat_as_typed_then_the_chat_is_read() {
        let notes = notes_of(&[("chat-a", 7), ("chat-b", 8)]);
        let service = Service::default();
        let chat = notes.chat_of(8).unwrap();
        reply(&service, &chat, "on my way\nsee you").await.unwrap();
        assert_eq!(
            *service.did.lock().unwrap(),
            [
                r#"send_text chat-b "on my way\nsee you" reply_to="" preview=true"#,
                "mark_read chat-b"
            ]
        );
        assert_eq!(notes.chat_of(9), None);
    }

    #[tokio::test]
    async fn a_reply_that_didnt_go_leaves_the_chat_unread_and_says_why() {
        let service = Service {
            refuses: true,
            ..Service::default()
        };
        let refused = reply(&service, "chat-a", "on my way").await.unwrap_err();
        assert_eq!(refused.to_string(), "not connected");
        assert_eq!(
            *service.did.lock().unwrap(),
            [r#"send_text chat-a "on my way" reply_to="" preview=true"#]
        );
    }

    #[test]
    fn a_code_is_found_only_where_the_words_say_it_is_one() {
        assert_eq!(
            one_time_code("Your OTP is 482913. Do not share it.").as_deref(),
            Some("482913")
        );
        assert_eq!(
            one_time_code("Use code 123-456 to sign in").as_deref(),
            Some("123456")
        );
        assert_eq!(
            one_time_code("123456 is your verification code").as_deref(),
            Some("123456")
        );
        assert_eq!(
            one_time_code("Rs 5000 paid. OTP 7781 for txn").as_deref(),
            Some("7781")
        );
        assert_eq!(one_time_code("Meeting in 2026 about the code"), None);
        assert_eq!(one_time_code("call me at 9876543210"), None);
        assert_eq!(one_time_code("pinned 482913 opinion"), None);
        assert_eq!(
            one_time_code("a location pin for India Gate (28.6129, 77.2295)"),
            None
        );
        assert_eq!(one_time_code("Your PIN is 4821").as_deref(), Some("4821"));
        assert_eq!(one_time_code("code: total 1,25000.50 due"), None);
    }
}
