use serde::Deserialize;

use super::loader_entry;
use super::loader_entry::MarsEntry;

const BOOT_ENTRY_KINDS: [&str; 2] = ["type1", "type2"];

#[derive(Deserialize)]
struct ListedEntry {
    #[serde(rename = "type")]
    kind: String,
    id: String,
    #[serde(rename = "isDefault")]
    is_default: bool,
}

pub fn only_default_entry(bootctl_list_json: &str) -> Result<String, String> {
    let listed: Vec<ListedEntry> = serde_json::from_str(bootctl_list_json)
        .map_err(|error| format!("bootctl list printed no entry list: {error}"))?;
    let boot_entries: Vec<&ListedEntry> = listed
        .iter()
        .filter(|entry| BOOT_ENTRY_KINDS.contains(&entry.kind.as_str()))
        .collect();
    match boot_entries.as_slice() {
        [entry] if entry.is_default => Ok(entry.id.clone()),
        [entry] => Err(format!("{} is listed but not the default", entry.id)),
        entries => Err(format!("it lists {} boot entries, not one", entries.len())),
    }
}

pub fn default_among_ours(bootctl_list_json: &str) -> Result<String, String> {
    let listed: Vec<ListedEntry> = serde_json::from_str(bootctl_list_json)
        .map_err(|error| format!("bootctl list printed no entry list: {error}"))?;
    let boot_entries: Vec<&ListedEntry> = listed
        .iter()
        .filter(|entry| BOOT_ENTRY_KINDS.contains(&entry.kind.as_str()))
        .collect();
    if let Some(other) = boot_entries
        .iter()
        .find(|entry| loader_entry::mars_entry(&entry.id).is_none())
    {
        return Err(format!("it lists {}, which is not Mars's", other.id));
    }
    let mains = boot_entries
        .iter()
        .filter(|entry| loader_entry::mars_entry(&entry.id) == Some(MarsEntry::Main))
        .count();
    if mains != 1 {
        return Err(format!("it lists {mains} main entries, not one"));
    }
    boot_entries
        .iter()
        .find(|entry| entry.is_default)
        .map(|entry| entry.id.clone())
        .ok_or_else(|| "it names no default".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_one_entry_must_be_the_default() {
        let listed = r#"[{"type":"type1","source":"esp","id":"mars.conf","title":"Mars Linux","isDefault":true,"isSelected":false},{"type":"auto","source":"esp","id":"auto-reboot-to-firmware-setup","isDefault":false}]"#;
        assert_eq!(only_default_entry(listed).as_deref(), Ok("mars.conf"));
        let not_default = r#"[{"type":"type1","id":"mars.conf","isDefault":false}]"#;
        assert!(only_default_entry(not_default).is_err());
        let two = r#"[{"type":"type1","id":"mars.conf","isDefault":true},{"type":"type2","id":"linux.efi","isDefault":false}]"#;
        assert!(only_default_entry(two).is_err());
        assert!(only_default_entry("[]").is_err());
        assert!(only_default_entry("No boot loader entries found.").is_err());
        assert!(only_default_entry(r#"[{"type":"type1","id":"mars.conf"}]"#).is_err());
    }

    #[test]
    fn a_used_system_may_start_its_undo_entry_but_nothing_else() {
        let on_trial = r#"[{"type":"type1","id":"mars.conf","isDefault":true},{"type":"type1","id":"mars-undo-12.conf","isDefault":false},{"type":"auto","id":"auto-reboot-to-firmware-setup","isDefault":false}]"#;
        assert_eq!(default_among_ours(on_trial).as_deref(), Ok("mars.conf"));
        let out_of_tries = r#"[{"type":"type1","id":"mars-undo-12.conf","isDefault":true},{"type":"type1","id":"mars.conf","isDefault":false}]"#;
        assert_eq!(
            default_among_ours(out_of_tries).as_deref(),
            Ok("mars-undo-12.conf")
        );
        let another = r#"[{"type":"type1","id":"mars.conf","isDefault":true},{"type":"type2","id":"linux.efi","isDefault":false}]"#;
        assert!(default_among_ours(another).is_err());
        let no_main = r#"[{"type":"type1","id":"mars-undo-12.conf","isDefault":true}]"#;
        assert!(default_among_ours(no_main).is_err());
        let no_default = r#"[{"type":"type1","id":"mars.conf","isDefault":false}]"#;
        assert!(default_among_ours(no_default).is_err());
    }
}
