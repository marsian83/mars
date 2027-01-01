mod asked;
mod audio;
mod bus;
mod chat_notes;
mod clock;
mod file_name;
mod gmail;
mod lock;
mod media_tool;
mod mime;
mod notify;
mod public_agent;
mod screen;
mod slack;
mod store;
mod telegram;
mod voice;
mod whatsapp;

use std::path::PathBuf;

use anyhow::{Result, bail};

pub fn state_root() -> Result<PathBuf> {
    let base = match std::env::var_os("XDG_STATE_HOME") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => match std::env::var_os("HOME") {
            Some(home) => PathBuf::from(home).join(".local/state"),
            None => bail!("neither XDG_STATE_HOME nor HOME is set"),
        },
    };
    Ok(base.join("mars"))
}

pub struct Account {
    pub id: String,
    pub service: String,
}

impl Account {
    pub fn state_dir(&self) -> Result<PathBuf> {
        let dir = state_root()?.join("inbox").join(&self.id);
        std::fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    pub fn cache_dir(&self) -> Result<PathBuf> {
        let base = match std::env::var_os("XDG_CACHE_HOME") {
            Some(dir) if !dir.is_empty() => PathBuf::from(dir),
            _ => match std::env::var_os("HOME") {
                Some(home) => PathBuf::from(home).join(".cache"),
                None => bail!("neither XDG_CACHE_HOME nor HOME is set"),
            },
        };
        let dir = base.join("mars/inbox").join(&self.id);
        std::fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    pub fn runtime_dir(&self) -> PathBuf {
        std::env::var_os("XDG_RUNTIME_DIR")
            .map_or_else(std::env::temp_dir, PathBuf::from)
            .join("mars-inbox")
            .join(&self.id)
    }
}

fn app_and_number(id: &str) -> (&str, &str) {
    let app = id.trim_end_matches(|c: char| c.is_ascii_digit());
    (app, &id[app.len()..])
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> Result<()> {
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("warn,mars_inbox=info"),
    )
    .init();
    let id = std::env::args().nth(1).unwrap_or_default();
    let (app, number) = app_and_number(&id);
    let account = |name: &str| Account {
        id: id.clone(),
        service: format!("{name}{number}"),
    };
    match app {
        "whatsapp" => Box::pin(whatsapp::run(account(whatsapp::APP))).await,
        "telegram" => Box::pin(telegram::run(account(telegram::APP))).await,
        "gmail" => gmail::run(account(gmail::APP)).await,
        "slack" => slack::run(account(slack::APP)).await,
        _ => bail!("usage: mars-inbox whatsapp|telegram|gmail|slack (a second account: whatsapp2)"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_account_is_its_app_and_a_number() {
        assert_eq!(app_and_number("whatsapp"), ("whatsapp", ""));
        assert_eq!(app_and_number("whatsapp2"), ("whatsapp", "2"));
        assert_eq!(app_and_number("telegram12"), ("telegram", "12"));
    }
}
