use std::io::ErrorKind;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use tokio::fs;
use tokio::sync::watch;

use super::seat::changed_or_due;
use crate::util::user_manager::UserManager;

const MACHINE_WIDE: [&str; 3] = [
    "hypridle.service",
    "mars-fn-keys.service",
    "mars-kbd-backlight-hotkey.service",
];
const TRIES_AGAIN_AFTER: Duration = Duration::from_secs(5);
pub(super) const RECORD: &str = "paused-units";

pub(super) async fn follow(record: PathBuf, mut behind: watch::Receiver<Option<bool>>) {
    loop {
        let now = *behind.borrow_and_update();
        let done = match now {
            Some(true) => pause(&record).await,
            Some(false) => resume(&record).await,
            None => Ok(()),
        };
        if let Err(error) = &done {
            log::warn!("session: services that act on the whole computer: {error:#}");
        }
        let due = done.is_err().then_some(TRIES_AGAIN_AFTER);
        if !changed_or_due(&mut behind, due).await {
            return;
        }
    }
}

async fn recorded(record: &Path) -> anyhow::Result<Vec<String>> {
    match fs::read_to_string(record).await {
        Ok(text) => Ok(text
            .lines()
            .filter(|unit| MACHINE_WIDE.contains(unit))
            .map(String::from)
            .collect()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

async fn pause(record: &Path) -> anyhow::Result<()> {
    let manager = UserManager::shared().await?;
    let mut paused = recorded(record).await?;
    for unit in MACHINE_WIDE {
        if !paused.iter().any(|known| known == unit) && manager.runs_or_is_queued(unit).await? {
            paused.push(unit.to_string());
        }
    }
    fs::write(record, paused.join("\n")).await?;
    let mut failed = Ok(());
    for unit in MACHINE_WIDE {
        if let Err(error) = manager.stop(unit).await {
            failed = Err(anyhow::anyhow!("stopping {unit}: {error}"));
        }
    }
    failed
}

async fn resume(record: &Path) -> anyhow::Result<()> {
    let paused = recorded(record).await?;
    if paused.is_empty() {
        return Ok(());
    }
    let manager = UserManager::shared().await?;
    let mut still_paused = Vec::new();
    let mut failed = Ok(());
    for unit in paused {
        if let Err(error) = manager.start(&unit).await {
            failed = Err(anyhow::anyhow!("starting {unit}: {error}"));
            still_paused.push(unit);
        }
    }
    if still_paused.is_empty() {
        fs::remove_file(record).await?;
    } else {
        fs::write(record, still_paused.join("\n")).await?;
    }
    failed
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::process;

    use super::*;

    #[tokio::test]
    async fn only_the_machine_wide_ones_are_ever_started_from_the_record() {
        let own_file = format!("mars-core-paused-units-{}", process::id());
        let record = env::temp_dir().join(own_file);
        assert!(recorded(&record).await.unwrap().is_empty());
        fs::write(
            &record,
            "hypridle.service\nsshd.service\n\nmars-fn-keys.service",
        )
        .await
        .unwrap();
        assert_eq!(
            recorded(&record).await.unwrap(),
            ["hypridle.service", "mars-fn-keys.service"]
        );
        fs::remove_file(&record).await.unwrap();
    }
}
