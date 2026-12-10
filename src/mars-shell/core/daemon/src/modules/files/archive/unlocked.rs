use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::util::fingerprint::Fingerprint;

#[derive(Clone, Default)]
pub struct Unlocked(Arc<Mutex<Vec<(Fingerprint, String)>>>);

impl Unlocked {
    pub(crate) fn keep(&self, archive: Fingerprint, password: &str) {
        let mut known = self.lock();
        known.retain(|(print, _)| !print.unchanged(&archive));
        known.push((archive, password.to_string()));
    }

    pub(crate) fn carry_over(&self, was: Fingerprint, now: Fingerprint, password: &str) {
        let mut known = self.lock();
        if let Some(entry) = known.iter_mut().find(|(print, _)| print.unchanged(&was)) {
            *entry = (now, password.to_string());
        }
    }

    pub(crate) fn forget(&self, archive: Fingerprint) {
        self.lock().retain(|(print, _)| !print.unchanged(&archive));
    }

    #[must_use]
    pub(crate) fn password_of(&self, archive: Fingerprint) -> Option<String> {
        self.lock()
            .iter()
            .find(|(print, _)| print.unchanged(&archive))
            .map(|(_, password)| password.clone())
    }

    fn lock(&self) -> MutexGuard<'_, Vec<(Fingerprint, String)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn print_of(path: &std::path::Path) -> Fingerprint {
        Fingerprint::read_through_links(path).unwrap()
    }

    #[test]
    fn a_changed_archive_keeps_its_password_only_while_it_is_still_unlocked() {
        let folder = std::env::temp_dir().join(format!("mars-unlocked-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let archive = folder.join("a.7z");
        std::fs::write(&archive, b"old").unwrap();
        let was = print_of(&archive);
        std::fs::write(&archive, b"rebuilt").unwrap();
        let now = print_of(&archive);
        let unlocked = Unlocked::default();

        unlocked.carry_over(was, now, "secret");
        assert_eq!(
            unlocked.password_of(now),
            None,
            "a closed archive's password isn't kept"
        );

        unlocked.keep(was, "secret");
        unlocked.carry_over(was, now, "secret");
        assert_eq!(unlocked.password_of(now).as_deref(), Some("secret"));
        assert_eq!(unlocked.password_of(was), None);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
