use std::sync::Arc;

use log::error;

use super::{Wa, calls};
use crate::chat_notes;
use crate::notify::{self, Outcome};

pub(super) fn watch(wa: &Arc<Wa>) {
    let wa = Arc::clone(wa);
    tokio::spawn(async move {
        let watched = notify::watch(|outcome| on_outcome(&wa, outcome)).await;
        if let Err(e) = watched {
            error!("notification buttons: {e}");
        }
    });
}

async fn on_outcome(wa: &Wa, outcome: Outcome) {
    if let Outcome::Action(id, key) = &outcome
        && let Some(button) = wa.calls.button(*id, key)
    {
        let Ok(wa) = wa.arc() else { return };
        let done = match button {
            "answer" => calls::answer(&wa).await,
            _ => calls::hang_up(&wa).await,
        };
        if let Err(e) = done {
            error!("call: {e}");
        }
        return;
    }
    chat_notes::on_outcome(wa, &wa.notes, wa.bus(), outcome).await;
}
