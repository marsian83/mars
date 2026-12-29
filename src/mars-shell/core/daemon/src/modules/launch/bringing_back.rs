use std::time::Duration;

use serde_json::json;
use tokio::time::timeout;

use super::board::Board;
use super::commands::{BRING_BACK, BringBack};
use super::skeleton::Eval;
use crate::hub::Hub;
use crate::mailbox::CmdError;

const ANSWER_WITHIN: Duration = Duration::from_secs(1);

pub async fn bring_back_minimized(hub: &Hub, desktop_id: &str) -> bool {
    let asked = BringBack {
        desktop_id: desktop_id.to_string(),
    };
    let answer = timeout(ANSWER_WITHIN, hub.ask(BRING_BACK, json!(asked))).await;
    matches!(answer, Ok(Ok(Ok(_))))
}

pub(super) async fn bring_back(
    board: &Board,
    eval: &Eval,
    desktop_id: &str,
) -> Result<(), CmdError> {
    for token in board.cards_waiting_for(desktop_id) {
        if eval.bring_back(token).await {
            return Ok(());
        }
    }
    Err(CmdError::new(
        "not_found",
        format!("{desktop_id}: no minimized launch"),
    ))
}
