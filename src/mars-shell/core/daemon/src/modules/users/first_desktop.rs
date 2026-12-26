use std::fs;
use std::path::Path;

use super::accounts::People;

const CHOICE: &str = "var/lib/mars-desktops/first";

#[must_use]
pub(super) fn chosen(root: &Path, people: &People) -> Option<u32> {
    let name = fs::read_to_string(root.join(CHOICE)).ok()?;
    people.named(name.trim()).map(|person| person.uid)
}
