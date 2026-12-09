use super::Tg;
use crate::chat_notes;
use crate::notify::Outcome;

pub(super) async fn on_outcome(tg: &Tg, outcome: Outcome) {
    chat_notes::on_outcome(tg, &tg.notes, tg.bus.get(), outcome).await;
}
