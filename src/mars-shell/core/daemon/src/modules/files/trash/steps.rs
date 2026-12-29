use std::cell::RefCell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Synced,
    Moved,
}

thread_local! {
    static TAKEN: RefCell<Vec<Step>> = const { RefCell::new(Vec::new()) };
    static SIDE_BY_SIDE: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    static ON_SYNCED: RefCell<Option<Box<dyn FnMut()>>> = const { RefCell::new(None) };
    static ON_MOVED: RefCell<Option<Box<dyn FnMut()>>> = const { RefCell::new(None) };
}

pub(crate) fn note(step: Step) {
    TAKEN.with_borrow_mut(|taken| taken.push(step));
    let hook = match step {
        Step::Synced => &ON_SYNCED,
        Step::Moved => &ON_MOVED,
    };
    hook.with_borrow_mut(|then| then.as_mut().map(|then| then()));
}

pub(crate) fn on_moved(then: impl FnMut() + 'static) {
    ON_MOVED.set(Some(Box::new(then)));
}

pub(crate) fn on_synced(then: impl FnMut() + 'static) {
    ON_SYNCED.set(Some(Box::new(then)));
}

pub(crate) fn note_side_by_side(threads: usize) {
    SIDE_BY_SIDE.with_borrow_mut(|taken| taken.push(threads));
}

pub(crate) fn side_by_side_taken() -> Vec<usize> {
    SIDE_BY_SIDE.take()
}

pub(crate) fn taken() -> Vec<Step> {
    TAKEN.take()
}
