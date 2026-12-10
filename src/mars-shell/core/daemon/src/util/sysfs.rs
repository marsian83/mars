use std::fs;
use std::path::Path;

use super::py;

#[must_use]
pub fn text(path: &Path) -> Option<String> {
    Some(py::strip(&fs::read_to_string(path).ok()?).to_string())
}

#[must_use]
pub fn int(path: &Path) -> Option<i64> {
    py::int(&fs::read_to_string(path).ok()?)
}
