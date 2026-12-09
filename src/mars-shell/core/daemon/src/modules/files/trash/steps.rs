
use std::cell::RefCell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Synced,
    Moved,
}

thread_local! {
    static TAKEN: RefCell<Vec<Step>> = const { RefCell::new(Vec::new()) };
    static ON_SYNCED: RefCell<Option<Box<dyn FnMut()>>> = const { RefCell::new(None) };
}

pub(crate) fn note(step: Step) {
    TAKEN.with_borrow_mut(|taken| taken.push(step));
    if step == Step::Synced {
        ON_SYNCED.with_borrow_mut(|then| then.as_mut().map(|then| then()));
    }
}

pub(crate) fn on_synced(then: impl FnMut() + 'static) {
    ON_SYNCED.set(Some(Box::new(then)));
}

pub(crate) fn taken() -> Vec<Step> {
    TAKEN.take()
}
