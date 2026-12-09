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
