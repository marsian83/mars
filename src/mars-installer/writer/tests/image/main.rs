#![expect(clippy::unwrap_used, reason = "tests stop at the first surprise")]

mod common;
mod faults;
mod fuzz;
mod seal;
mod write;
