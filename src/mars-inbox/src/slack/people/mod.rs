mod fetch;
mod learn;
mod person;
mod picture;
mod roster;

pub(super) use fetch::want;
pub(super) use learn::learn;
pub(super) use person::{Person, is_person, merged, person_of};
pub(super) use picture::picture;
pub(super) use roster::People;
