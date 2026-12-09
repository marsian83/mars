use super::Gm;
use super::mail::{Mail, topic};
use crate::chat_notes;
use crate::notify::Outcome;
use crate::store::preview;

pub(super) async fn show(gm: &Gm, chat: &str, mail: &Mail) {
    let line = format!("{}: {}", topic(&mail.subject), preview(&mail.text));
    gm.notes.show(chat, mail.from.called(), line, None).await;
}

pub(super) async fn on_outcome(gm: &Gm, outcome: Outcome) {
    chat_notes::on_outcome(gm, &gm.notes, gm.bus.get(), outcome).await;
}
