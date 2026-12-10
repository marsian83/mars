use std::sync::Arc;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::PoisonError;

use super::note::Note;

type Check = dyn Fn(&Note) -> Option<bool> + Send + Sync;
type Quieter = Box<Check>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    ShownElsewhere,
    NotShown,
    Maybe,
}

struct Registered {
    owner: String,
    quieter: Arc<Check>,
}

#[derive(Clone, Default)]
pub struct Quieters(Arc<Mutex<Vec<Registered>>>);

impl Quieters {
    fn registered(&self) -> MutexGuard<'_, Vec<Registered>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn register(&self, owner: &str, quieter: Quieter) {
        let mut quieters = self.registered();
        quieters.retain(|registered| registered.owner != owner);
        quieters.push(Registered {
            owner: owner.to_string(),
            quieter: Arc::from(quieter),
        });
    }

    #[must_use]
    pub(super) fn verdict(&self, note: &Note) -> Verdict {
        let quieters: Vec<_> = self
            .registered()
            .iter()
            .map(|registered| Arc::clone(&registered.quieter))
            .collect();
        let mut verdict = Verdict::NotShown;
        for quieter in quieters {
            match quieter(note) {
                Some(true) => return Verdict::ShownElsewhere,
                None => verdict = Verdict::Maybe,
                Some(false) => {}
            }
        }
        verdict
    }
}
