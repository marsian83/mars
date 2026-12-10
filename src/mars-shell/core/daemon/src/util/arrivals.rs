use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::watch;

#[derive(Clone, Debug, PartialEq)]
pub struct Arrival {
    pub folder: PathBuf,
    pub name: String,
    pub job: String,
    pub fraction: f64,
    pub total: u64,
    pub merging: bool,
}

struct Shared {
    arrivals: Mutex<Vec<Arrival>>,
    changes: watch::Sender<()>,
}

#[derive(Clone)]
pub struct ArrivalBoard {
    shared: Arc<Shared>,
}

impl Default for ArrivalBoard {
    fn default() -> ArrivalBoard {
        ArrivalBoard {
            shared: Arc::new(Shared {
                arrivals: Mutex::new(Vec::new()),
                changes: watch::Sender::new(()),
            }),
        }
    }
}

impl ArrivalBoard {
    pub fn set(&self, arrivals: Vec<Arrival>) {
        let mut current = self.lock();
        if *current == arrivals {
            return;
        }
        *current = arrivals;
        drop(current);
        self.shared.changes.send_replace(());
    }

    #[must_use]
    pub fn in_folder(&self, folder: &Path) -> Vec<Arrival> {
        self.lock()
            .iter()
            .filter(|arrival| arrival.folder == folder)
            .cloned()
            .collect()
    }

    #[must_use]
    pub fn subscribe(&self) -> watch::Receiver<()> {
        self.shared.changes.subscribe()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Arrival>> {
        self.shared
            .arrivals
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

#[must_use]
pub fn only_fractions_moved(was: &[Arrival], now: &[Arrival]) -> bool {
    was.len() == now.len()
        && was.iter().zip(now).all(|(was, now)| {
            was.folder == now.folder
                && was.name == now.name
                && was.job == now.job
                && was.total == now.total
                && was.merging == now.merging
        })
}

#[must_use]
pub fn part_name(name: &str, job: &str) -> String {
    format!(".{name}{PART_MARK}{job}")
}

#[must_use]
pub fn arriving_name(temp: &str) -> Option<(&str, &str)> {
    let (name, job) = temp.strip_prefix('.')?.rsplit_once(PART_MARK)?;
    (!name.is_empty() && !job.is_empty()).then_some((name, job))
}

pub const PART_MARK: &str = ".mars-part-";

#[cfg(test)]
mod tests {
    use std::slice;

    use super::*;

    #[test]
    fn a_temp_name_reads_back_as_its_final_name_and_job() {
        assert_eq!(
            arriving_name(".a.tar.gz.mars-part-12"),
            Some(("a.tar.gz", "12"))
        );
        assert_eq!(arriving_name(&part_name("a b", "7")), Some(("a b", "7")));
        assert_eq!(arriving_name(".hidden"), None);
        assert_eq!(arriving_name("a.mars-part-3"), None);
    }

    #[test]
    fn the_board_only_announces_real_changes() {
        let board = ArrivalBoard::default();
        let mut changes = board.subscribe();
        changes.mark_unchanged();
        board.set(Vec::new());
        assert!(!changes.has_changed().unwrap());
        let arrival = Arrival {
            folder: PathBuf::from("/in"),
            name: "a".into(),
            job: "1".into(),
            fraction: 0.5,
            total: 10,
            merging: false,
        };
        board.set(vec![arrival.clone()]);
        assert!(changes.has_changed().unwrap());
        assert_eq!(board.in_folder(Path::new("/in")), vec![arrival]);
        assert!(board.in_folder(Path::new("/elsewhere")).is_empty());
    }

    #[test]
    fn a_new_fraction_alone_is_told_apart_from_a_new_arrival() {
        let arrival = Arrival {
            folder: PathBuf::from("/in"),
            name: "a".into(),
            job: "1".into(),
            fraction: 0.5,
            total: 10,
            merging: false,
        };
        let further = Arrival {
            fraction: 0.6,
            ..arrival.clone()
        };
        let resized = Arrival {
            total: 11,
            ..further.clone()
        };
        let was = slice::from_ref(&arrival);
        assert!(only_fractions_moved(was, slice::from_ref(&further)));
        assert!(!only_fractions_moved(was, &[resized]));
        assert!(!only_fractions_moved(was, &[further.clone(), further]));
    }
}
