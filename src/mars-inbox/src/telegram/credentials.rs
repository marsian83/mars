use anyhow::{Result, bail};

const API_FILE: &str = include_str!("../../telegram-app");
const HASH_LENGTH: usize = 32;

pub(super) fn app() -> Result<(i32, &'static str)> {
    let mut lines = API_FILE
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'));
    let id = lines
        .next()
        .and_then(|id| id.parse::<i32>().ok())
        .filter(|id| *id > 0);
    let hash = lines.next().filter(|hash| hash.len() == HASH_LENGTH);
    match (id, hash) {
        (Some(id), Some(hash)) => Ok((id, hash)),
        _ => {
            bail!("no Telegram app id: put its api_id and api_hash in src/mars-inbox/telegram-app")
        }
    }
}
