use super::boot_files;
use super::failures;
use super::layout::EspPlace;
use super::target_files::TargetFiles;
use crate::steps::StepError;

const ENTRY_SUFFIX: &str = ".conf";
const COUNTER_MARK: char = '+';
const TRIES_DONE_MARK: char = '-';
const UNDO_ENTRY_PREFIX: &str = "mars-undo-";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarsEntry {
    Main,
    Undo,
}

#[must_use]
pub fn entry_id(file_name: &str) -> String {
    let counted = file_name
        .strip_suffix(ENTRY_SUFFIX)
        .and_then(|stem| stem.rsplit_once(COUNTER_MARK))
        .filter(|(_, counter)| is_boot_counter(counter));
    match counted {
        Some((id_stem, _)) => format!("{id_stem}{ENTRY_SUFFIX}"),
        None => file_name.to_owned(),
    }
}

#[must_use]
pub fn mars_entry(file_name: &str) -> Option<MarsEntry> {
    let id = entry_id(file_name);
    if id == boot_files::MAIN_ENTRY_ID {
        return Some(MarsEntry::Main);
    }
    id.strip_prefix(UNDO_ENTRY_PREFIX)
        .and_then(|rest| rest.strip_suffix(ENTRY_SUFFIX))
        .filter(|snapshot| is_number(snapshot))
        .map(|_| MarsEntry::Undo)
}

pub(crate) async fn main_entry_file(
    files: &TargetFiles<'_>,
    esp: &EspPlace,
) -> Result<String, StepError> {
    let folder = boot_files::entries_folder(esp);
    let names = files.names_in(&folder).await?;
    let mains: Vec<&String> = names
        .iter()
        .filter(|name| mars_entry(name) == Some(MarsEntry::Main))
        .collect();
    match mains.as_slice() {
        [] => Ok(boot_files::main_entry_path(esp)),
        [name] => Ok(format!("{folder}/{name}")),
        several => Err(failures::not_as_planned(
            "find the main boot entry",
            &format!("{several:?} are all the main entry"),
            files.effect,
        )),
    }
}

fn is_boot_counter(counter: &str) -> bool {
    let (left, done) = counter
        .split_once(TRIES_DONE_MARK)
        .unwrap_or((counter, "0"));
    is_number(left) && is_number(done)
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_counted_entry_has_the_id_of_the_uncounted_one() {
        assert_eq!(entry_id("mars.conf"), "mars.conf");
        assert_eq!(entry_id("mars+3.conf"), "mars.conf");
        assert_eq!(entry_id("mars+0-3.conf"), "mars.conf");
        assert_eq!(entry_id("mars-undo-12+2-1.conf"), "mars-undo-12.conf");
        assert_eq!(entry_id("mars+x.conf"), "mars+x.conf");
        assert_eq!(entry_id("mars+3-.conf"), "mars+3-.conf");
        assert_eq!(entry_id("mars+3"), "mars+3");
    }

    #[test]
    fn the_main_entry_counted_or_not_and_undo_entries_are_ours() {
        assert_eq!(mars_entry("mars.conf"), Some(MarsEntry::Main));
        assert_eq!(mars_entry("mars+2-1.conf"), Some(MarsEntry::Main));
        assert_eq!(mars_entry("mars-undo-7.conf"), Some(MarsEntry::Undo));
        assert_eq!(mars_entry("mars-undo-7+1.conf"), Some(MarsEntry::Undo));
        assert_eq!(mars_entry("mars-undo-.conf"), None);
        assert_eq!(mars_entry("mars-undo-7a.conf"), None);
        assert_eq!(mars_entry("other.conf"), None);
        assert_eq!(mars_entry("marsx.conf"), None);
    }
}
