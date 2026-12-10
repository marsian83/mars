use std::fs;
use std::path::Path;

const THEME_SUFFIX: &str = ".toml";
const FIRST_THEME: &str = "mars";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Theme {
    pub(crate) id: String,
    pub(crate) name: String,
}

#[must_use]
pub(crate) fn read_themes(dir: &Path) -> Vec<Theme> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut themes: Vec<Theme> = entries
        .flatten()
        .filter_map(|entry| {
            let file_name = entry.file_name();
            let id = file_name.to_str()?.strip_suffix(THEME_SUFFIX)?.to_owned();
            let text = fs::read_to_string(entry.path()).ok()?;
            Some(theme_of(id, &text))
        })
        .collect();
    themes.sort_by(|left, right| {
        (left.id != FIRST_THEME, &left.name).cmp(&(right.id != FIRST_THEME, &right.name))
    });
    themes
}

#[must_use]
fn theme_of(id: String, text: &str) -> Theme {
    let name = text
        .lines()
        .map(str::trim)
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.split_once('='))
        .find(|(key, _)| key.trim() == "name")
        .map(|(_, value)| value.trim().trim_matches('"').to_owned())
        .filter(|name| !name.is_empty());
    Theme {
        name: name.unwrap_or_else(|| id.clone()),
        id,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_theme_is_named_by_its_top_level_name() {
        let theme = theme_of(
            "nord".to_owned(),
            "# a scheme\nname = \"Nord\"\n[colors]\nname = \"x\"\n",
        );
        assert_eq!(theme.name, "Nord");
        let unnamed = theme_of("plain".to_owned(), "[colors]\nname = \"x\"\n");
        assert_eq!(unnamed.name, "plain");
    }

    #[test]
    fn mars_comes_first_and_the_rest_by_name() {
        let dir = tempfile::tempdir().unwrap();
        for (file, text) in [
            ("nord.toml", "name = \"Nord\"\n"),
            ("mars.toml", "name = \"Mars\"\n"),
            ("amber.toml", "name = \"Amber\"\n"),
            ("notes.md", ""),
        ] {
            fs::write(dir.path().join(file), text).unwrap();
        }
        let names: Vec<String> = read_themes(dir.path())
            .into_iter()
            .map(|theme| theme.name)
            .collect();
        assert_eq!(names, ["Mars", "Amber", "Nord"]);
    }
}
