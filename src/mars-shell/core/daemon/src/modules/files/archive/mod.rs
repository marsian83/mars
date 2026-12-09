pub(crate) mod child;
pub(crate) mod compress;
pub(crate) mod index;
pub(crate) mod names;
pub(crate) mod note;
pub(crate) mod password;
pub(crate) mod path;
pub(crate) mod rebuild;
mod sevenzip;
pub(crate) mod unlocked;
pub(crate) mod unpack;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod unpack_tests;

mod archives;
mod opened;
mod reading;

pub(super) use archives::{Archives, Shown};
pub(crate) use path::Inside;
pub(super) use reading::Step;
pub(crate) use reading::StopsOnDrop;

#[cfg(test)]
use opened::{Opened, State};
#[cfg(test)]
use reading::Reading;
