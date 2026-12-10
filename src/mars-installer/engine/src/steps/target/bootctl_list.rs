use serde::Deserialize;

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
}
