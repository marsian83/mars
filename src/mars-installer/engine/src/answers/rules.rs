use std::fs;
use std::io;
use std::path::Path;

use mars_install_proto::CatalogKeyboard;
use mars_install_proto::CatalogZone;

const UTF8_CHARSET: &str = "UTF-8";
const THEME_SUFFIX: &str = ".toml";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnswerRules {
    pub keyboards: Vec<CatalogKeyboard>,
    pub zones: Vec<CatalogZone>,
    pub locales: Vec<String>,
    pub themes: Vec<String>,
}

#[must_use]
pub fn utf8_locales(supported: &str) -> Vec<String> {
    supported
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let locale = fields.next()?;
            (fields.next() == Some(UTF8_CHARSET)).then(|| locale.to_owned())
        })
        .collect()
}

pub fn theme_names(themes_dir: &Path) -> io::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(themes_dir)? {
        let file_name = entry?.file_name();
        if let Some(name) = file_name.to_string_lossy().strip_suffix(THEME_SUFFIX) {
            names.push(name.to_owned());
        }
    }
    names.sort();
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_utf8_locales_are_offered() {
        let supported =
            "en_US.UTF-8 UTF-8\nen_US ISO-8859-1\nde_DE.UTF-8 UTF-8\n\nsr_RS@latin UTF-8\n";
        assert_eq!(
            utf8_locales(supported),
            ["en_US.UTF-8", "de_DE.UTF-8", "sr_RS@latin"]
        );
    }

    #[test]
    fn themes_are_the_scheme_files_by_name() {
        let dir = tempfile::tempdir().unwrap();
        for file in ["mars.toml", "nord.toml", "README.md"] {
            fs::write(dir.path().join(file), b"").unwrap();
        }
        assert_eq!(theme_names(dir.path()).unwrap(), ["mars", "nord"]);
    }
}
