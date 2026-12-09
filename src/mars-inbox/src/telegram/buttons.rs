//! A bot's buttons under its messages: shown as rows of (label, address), the address only
//! for a button that opens a link; the others are pressed (`Press`). Buttons under the
//! message (inline) answer through the bot; a keyboard's buttons send their label as a text.

use anyhow::{Result, anyhow, bail};
use grammers_client::message::InputMessage;
use grammers_tl_types::{self as tl, Serializable};

use super::{Tg, sync};

/// What pressing a button does.
#[derive(Debug, PartialEq)]
enum Press {
    /// The bot is asked, with the button's data.
    Callback(Vec<u8>),
    /// The label goes to the chat as a text (a keyboard's plain button).
    Say(String),
    /// It is a link: there is nothing to press.
    Open(String),
    /// Something to copy: given back to show.
    Copy(String),
    /// What only Telegram's own apps do, said in a few words.
    Cannot(&'static str),
}

/// A message's buttons, in rows of (label, address).
pub fn rows(markup: Option<&tl::enums::ReplyMarkup>) -> Vec<Vec<(String, String)>> {
    use tl::enums::{
        InlineButtonType as I, KeyboardButton, KeyboardButtonRow, KeyboardInlineButton,
        KeyboardInlineButtonRow,
    };
    match markup {
        Some(tl::enums::ReplyMarkup::ReplyInlineMarkup(markup)) => markup
            .rows
            .iter()
            .map(|KeyboardInlineButtonRow::Row(row)| {
                row.buttons
                    .iter()
                    .map(|KeyboardInlineButton::Button(button)| {
                        let url = match &button.r#type {
                            I::Url(link) => link.url.clone(),
                            I::UrlAuth(link) => link.url.clone(),
                            _ => String::new(),
                        };
                        (button.text.clone(), url)
                    })
                    .collect()
            })
            .collect(),
        Some(tl::enums::ReplyMarkup::ReplyKeyboardMarkup(markup)) => markup
            .rows
            .iter()
            .map(|KeyboardButtonRow::Row(row)| {
                row.buttons
                    .iter()
                    .map(|KeyboardButton::Button(button)| (button.text.clone(), String::new()))
                    .collect()
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// What pressing the button at `row`, `col` does; None where there is no such button.
fn press_of(markup: &tl::enums::ReplyMarkup, row: usize, col: usize) -> Option<Press> {
    use tl::enums::{
        ButtonType as B, InlineButtonType as I, KeyboardButton, KeyboardButtonRow,
        KeyboardInlineButton, KeyboardInlineButtonRow,
    };
    match markup {
        tl::enums::ReplyMarkup::ReplyInlineMarkup(markup) => {
            let KeyboardInlineButtonRow::Row(found) = markup.rows.get(row)?;
            let KeyboardInlineButton::Button(button) = found.buttons.get(col)?;
            Some(match &button.r#type {
                I::Callback(callback) if callback.requires_password => {
                    Press::Cannot("it asks for your Telegram password")
                }
                I::Callback(callback) => Press::Callback(callback.data.clone()),
                I::Url(link) => Press::Open(link.url.clone()),
                I::UrlAuth(link) => Press::Open(link.url.clone()),
                I::Copy(copy) => Press::Copy(copy.copy_text.clone()),
                I::Game => Press::Cannot("it starts a game"),
                I::SwitchInline(_) => Press::Cannot("it writes to the bot from another chat"),
                I::WebView(_) => Press::Cannot("it opens a mini app"),
                I::Buy => Press::Cannot("it is a payment"),
                I::Disabled => Press::Cannot("it is switched off"),
                _ => Press::Cannot("only Telegram's own apps have this kind of button"),
            })
        }
        tl::enums::ReplyMarkup::ReplyKeyboardMarkup(markup) => {
            let KeyboardButtonRow::Row(found) = markup.rows.get(row)?;
            let KeyboardButton::Button(button) = found.buttons.get(col)?;
            Some(match &button.r#type {
                B::Default => Press::Say(button.text.clone()),
                B::RequestPhone => Press::Cannot("it shares your phone number"),
                B::RequestGeoLocation => Press::Cannot("it shares where you are"),
                B::RequestPoll(_) => Press::Cannot("it asks you to make a poll"),
                _ => Press::Cannot("only Telegram's own apps have this kind of button"),
            })
        }
        _ => None,
    }
}

/// Presses a button under a kept message: what the bot answered, to show a moment (empty
/// for nothing). A link's button gives back its address.
pub async fn press(tg: &Tg, chat: &str, message: &str, row: u32, col: u32) -> Result<String> {
    let raw = tg
        .store
        .raw(chat, message)?
        .and_then(|(raw, _)| raw)
        .and_then(|raw| sync::decode(&raw));
    let Some(tl::enums::Message::Message(raw)) = raw else {
        bail!("that message has no buttons")
    };
    let markup = raw
        .reply_markup
        .as_ref()
        .ok_or_else(|| anyhow!("that message has no buttons"))?;
    let pressed = press_of(markup, row as usize, col as usize)
        .ok_or_else(|| anyhow!("that button is gone"))?;
    let client = tg.client()?;
    match pressed {
        Press::Callback(data) => {
            let peer = sync::peer_ref(tg, chat).await?;
            let asked = tl::functions::messages::GetBotCallbackAnswer {
                game: false,
                peer: peer.into(),
                msg_id: sync::message_id(message)?,
                data: Some(data),
                password: None,
            };
            match client.invoke(&asked).await {
                Ok(tl::enums::messages::BotCallbackAnswer::Answer(answer)) => Ok(answer
                    .message
                    .filter(|m| !m.is_empty())
                    .or(answer.url)
                    .unwrap_or_default()),
                // (a bot that does its work without a word back)
                Err(e) if e.is("BOT_RESPONSE_TIMEOUT") => Ok(String::new()),
                Err(e) => Err(e.into()),
            }
        }
        Press::Say(label) => {
            let peer = sync::peer_ref(tg, chat).await?;
            let sent = client
                .send_message(
                    peer,
                    InputMessage::new()
                        .text(label)
                        .reply_to(tg.reply_in(chat, "")),
                )
                .await?;
            tg.sent(&sent).await;
            Ok(String::new())
        }
        Press::Open(url) => Ok(url),
        Press::Copy(text) => Ok(text),
        Press::Cannot(why) => bail!("This button works only in Telegram's own apps: {why}."),
    }
}

/// An edited message kept as it is now (a bot changes its buttons by editing). True when
/// its buttons or its media changed.
pub fn refresh(tg: &Tg, chat: &str, id: &str, now: &tl::enums::Message) -> bool {
    let tl::enums::Message::Message(new) = now else {
        return false;
    };
    let before = tg
        .store
        .raw(chat, id)
        .ok()
        .flatten()
        .and_then(|(raw, _)| raw)
        .and_then(|raw| sync::decode(&raw));
    let Some(tl::enums::Message::Message(old)) = before else {
        return false;
    };
    if tg.store.set_raw(chat, id, &now.to_bytes()).is_err() {
        return false;
    }
    old.reply_markup != new.reply_markup || old.media != new.media
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inline(text: &str, r#type: tl::enums::InlineButtonType) -> tl::enums::KeyboardInlineButton {
        tl::types::KeyboardInlineButton {
            style: None,
            text: text.to_string(),
            r#type,
        }
        .into()
    }

    fn markup() -> tl::enums::ReplyMarkup {
        let url = tl::types::InlineButtonTypeUrl {
            url: "https://example.com".to_string(),
        }
        .into();
        let yes = tl::types::InlineButtonTypeCallback {
            requires_password: false,
            data: b"yes".to_vec(),
        }
        .into();
        let pay = tl::types::InlineButtonTypeCallback {
            requires_password: true,
            data: b"pay".to_vec(),
        }
        .into();
        let game = tl::enums::InlineButtonType::Game;
        tl::types::ReplyInlineMarkup {
            force_reply: false,
            rows: vec![
                tl::types::KeyboardInlineButtonRow {
                    buttons: vec![inline("Site", url), inline("Yes", yes)],
                }
                .into(),
                tl::types::KeyboardInlineButtonRow {
                    buttons: vec![inline("Pay", pay), inline("Play", game)],
                }
                .into(),
            ],
        }
        .into()
    }

    #[test]
    fn inline_buttons_become_rows() {
        let shown = rows(Some(&markup()));
        assert_eq!(
            shown,
            vec![
                vec![
                    ("Site".to_string(), "https://example.com".to_string()),
                    ("Yes".to_string(), String::new())
                ],
                vec![
                    ("Pay".to_string(), String::new()),
                    ("Play".to_string(), String::new())
                ],
            ]
        );
        assert!(rows(None).is_empty());
        let hidden = tl::types::ReplyKeyboardHide { selective: false }.into();
        assert!(rows(Some(&hidden)).is_empty());
    }

    #[test]
    fn pressing_inline_buttons() {
        let m = markup();
        assert_eq!(
            press_of(&m, 0, 0),
            Some(Press::Open("https://example.com".to_string()))
        );
        assert_eq!(press_of(&m, 0, 1), Some(Press::Callback(b"yes".to_vec())));
        assert!(matches!(press_of(&m, 1, 0), Some(Press::Cannot(_))));
        assert!(matches!(press_of(&m, 1, 1), Some(Press::Cannot(_))));
        assert_eq!(press_of(&m, 2, 0), None);
        assert_eq!(press_of(&m, 0, 2), None);
    }

    #[test]
    fn keyboards_send_their_labels() {
        let button = |text: &str, r#type: tl::enums::ButtonType| -> tl::enums::KeyboardButton {
            tl::types::KeyboardButton {
                style: None,
                text: text.to_string(),
                r#type,
            }
            .into()
        };
        let keyboard: tl::enums::ReplyMarkup = tl::types::ReplyKeyboardMarkup {
            resize: true,
            single_use: false,
            selective: false,
            persistent: false,
            force_reply: false,
            rows: vec![
                tl::types::KeyboardButtonRow {
                    buttons: vec![
                        button("Menu", tl::enums::ButtonType::Default),
                        button("Help", tl::enums::ButtonType::Default),
                    ],
                }
                .into(),
                tl::types::KeyboardButtonRow {
                    buttons: vec![button(
                        "Share my number",
                        tl::enums::ButtonType::RequestPhone,
                    )],
                }
                .into(),
            ],
            placeholder: None,
        }
        .into();
        assert_eq!(
            rows(Some(&keyboard)),
            vec![
                vec![
                    ("Menu".to_string(), String::new()),
                    ("Help".to_string(), String::new())
                ],
                vec![("Share my number".to_string(), String::new())],
            ]
        );
        assert_eq!(
            press_of(&keyboard, 0, 1),
            Some(Press::Say("Help".to_string()))
        );
        assert!(matches!(press_of(&keyboard, 1, 0), Some(Press::Cannot(_))));
    }
}
