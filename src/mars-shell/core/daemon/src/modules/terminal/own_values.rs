use std::future;
use std::pin::Pin;

use super::values::Values;
use super::{ghostty_file, ghostty_values};

type Asking = Pin<Box<dyn Future<Output = Option<Values>> + Send + Sync>>;

pub(super) struct OwnValues {
    last: Values,
    are_current: bool,
    are_followed: bool,
    asking: Option<Asking>,
}

impl OwnValues {
    pub(super) fn new() -> OwnValues {
        OwnValues {
            last: Values::MARS,
            are_current: false,
            are_followed: false,
            asking: None,
        }
    }

    pub(super) fn follow(&mut self, followed: bool) {
        self.are_followed = followed;
        self.are_current = false;
        self.asking = followed.then(ask);
    }

    pub(super) fn ask_again(&mut self) {
        self.follow(self.are_followed);
    }

    pub(super) fn last(&self) -> Values {
        self.last
    }

    pub(super) async fn answered(&mut self) -> Option<Values> {
        let Some(asking) = &mut self.asking else {
            return future::pending().await;
        };
        let answer = asking.await;
        self.asking = None;
        if let Some(values) = answer {
            self.last = values;
            self.are_current = self.are_followed;
        }
        answer
    }

    pub(super) async fn current(&mut self) -> Option<Values> {
        if self.are_current {
            return Some(self.last);
        }
        self.asking.get_or_insert_with(ask);
        self.answered().await
    }
}

fn ask() -> Asking {
    Box::pin(async { ghostty_values::without_our_file(&ghostty_file::path()).await })
}
