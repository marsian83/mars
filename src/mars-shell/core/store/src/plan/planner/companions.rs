use std::fs;
use std::io;

use toml_edit::DocumentMut;
use toml_edit::TomlError;

use crate::plan::curated_file;

const WITH_TABLE: &str = "with";

#[must_use]
pub(super) fn of(app: &str) -> Vec<String> {
    let path = curated_file();
    match fs::read_to_string(&path) {
        Ok(text) => listed(&text, app).unwrap_or_else(|error| {
            log::warn!("reading {}: {error}", path.display());
            Vec::new()
        }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(error) => {
            log::warn!("reading {}: {error}", path.display());
            Vec::new()
        }
    }
}

fn listed(text: &str, app: &str) -> Result<Vec<String>, TomlError> {
    let document: DocumentMut = text.parse()?;
    Ok(document
        .get(WITH_TABLE)
        .and_then(|item| item.as_array_of_tables())
        .into_iter()
        .flatten()
        .filter(|table| table.get("app").and_then(|item| item.as_str()) == Some(app))
        .filter_map(|table| table.get("packages")?.as_array())
        .flatten()
        .filter_map(|package| package.as_str())
        .filter(|package| !package.is_empty())
        .map(String::from)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::listed;

    #[test]
    fn an_app_comes_with_the_packages_its_with_tables_name() {
        let text = r#"
[[link]]
app = "com.valvesoftware.Steam"
package = "steam"

[[with]]
app = "com.valvesoftware.Steam"
packages = ["proton-ge-custom-bin", ""]

[[with]]
app = "org.example.Other"
packages = ["other-tool"]
"#;
        assert_eq!(
            listed(text, "com.valvesoftware.Steam").unwrap(),
            ["proton-ge-custom-bin"]
        );
        assert!(listed(text, "org.example.Missing").unwrap().is_empty());
        assert!(listed("[[with]]\napp = 1\n", "x").unwrap().is_empty());
        assert!(listed("[[with", "x").is_err());
    }
}
