use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use mars_install_proto::CatalogTheme;

const THEMES_FOLDER: &str = "themes";
const WALLPAPERS_FOLDER: &str = "wallpapers";
const THEME_SUFFIX: &str = ".toml";
const WALLPAPER_KINDS: [&str; 3] = ["jpg", "webp", "png"];
const FIRST_THEME: &str = "mars";
const COLORS_SECTION: &str = "colors";
const NAME_KEY: &str = "name";
const BACKGROUND: &str = "bg";
const LIGHT_SUM: u16 = 255;

pub fn read_themes(data_dir: &Path) -> io::Result<Vec<CatalogTheme>> {
    let wallpapers = data_dir.join(WALLPAPERS_FOLDER);
    let mut themes = Vec::new();
    for entry in fs::read_dir(data_dir.join(THEMES_FOLDER))? {
        let entry = entry?;
        let file_name = entry.file_name();
        let Some(id) = file_name
            .to_str()
            .and_then(|name| name.strip_suffix(THEME_SUFFIX))
        else {
            continue;
        };
        let text = fs::read_to_string(entry.path())?;
        if let Some(mut theme) = theme_of(id, &text) {
            theme.wallpaper = wallpaper_for(&wallpapers, id);
            themes.push(theme);
        }
    }
    themes.sort_by(|left, right| {
        (left.id != FIRST_THEME, &left.name, &left.id).cmp(&(
            right.id != FIRST_THEME,
            &right.name,
            &right.id,
        ))
    });
    Ok(themes)
}

fn theme_of(id: &str, text: &str) -> Option<CatalogTheme> {
    let mut name = None;
    let mut section = String::new();
    let mut colors = BTreeMap::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(header) = line.strip_prefix('[') {
            header
                .split(']')
                .next()
                .unwrap_or_default()
                .trim()
                .clone_into(&mut section);
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), unquoted(value));
        if section.is_empty() && key == NAME_KEY && !value.is_empty() {
            name = Some(value.to_owned());
        } else if section == COLORS_SECTION && rgb_of(value).is_some() {
            colors.insert(key.to_owned(), value.to_owned());
        }
    }
    if colors.is_empty() {
        return None;
    }
    let dark = colors
        .get(BACKGROUND)
        .map(String::as_str)
        .and_then(rgb_of)
        .is_none_or(is_dark);
    Some(CatalogTheme {
        id: id.to_owned(),
        name: name.unwrap_or_else(|| id.to_owned()),
        dark,
        colors,
        wallpaper: None,
    })
}

fn unquoted(value: &str) -> &str {
    let value = value.trim();
    value
        .strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .unwrap_or(value)
}

fn rgb_of(color: &str) -> Option<[u8; 3]> {
    let digits = color.strip_prefix('#')?;
    if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |at: usize, width: usize| u8::from_str_radix(&digits[at..at + width], 16).ok();
    match digits.len() {
        3 => {
            let short = |at| channel(at, 1).map(|nibble| nibble * 17);
            Some([short(0)?, short(1)?, short(2)?])
        }
        6 => Some([channel(0, 2)?, channel(2, 2)?, channel(4, 2)?]),
        8 => Some([channel(2, 2)?, channel(4, 2)?, channel(6, 2)?]),
        _ => None,
    }
}

fn is_dark(rgb: [u8; 3]) -> bool {
    let brightest = rgb.iter().max().copied().unwrap_or_default();
    let dimmest = rgb.iter().min().copied().unwrap_or_default();
    u16::from(brightest) + u16::from(dimmest) < LIGHT_SUM
}

fn wallpaper_for(folder: &Path, id: &str) -> Option<String> {
    WALLPAPER_KINDS
        .iter()
        .map(|kind| folder.join(format!("{id}.{kind}")))
        .find(|path| path.exists())
        .map(|path| path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARS: &str = "name = \"Mars\"\ntags = [\"warm\"]\n# a comment\n\n[colors]\nbg = \"#121212\"\naccent     = \"#FF8A4C\"\nnot_a_colour = \"warm\"\n\n[syntax]\nname = \"other\"\nkeyword = \"#FF8A4C\"\n";

    #[test]
    fn a_scheme_gives_its_name_its_colours_and_whether_it_is_dark() {
        let theme = theme_of("mars", MARS).unwrap();
        assert_eq!(theme.name, "Mars");
        assert!(theme.dark);
        assert_eq!(
            theme.colors,
            BTreeMap::from([
                ("accent".to_owned(), "#FF8A4C".to_owned()),
                ("bg".to_owned(), "#121212".to_owned()),
            ])
        );
        let light = theme_of("paper", "[colors]\nbg = \"#fafafa\"\n").unwrap();
        assert!(!light.dark);
        assert_eq!(light.name, "paper");
        assert!(theme_of("empty", "name = \"Empty\"\n").is_none());
    }

    #[test]
    fn colours_are_hex_in_the_three_lengths_qt_reads() {
        assert_eq!(rgb_of("#fff"), Some([255, 255, 255]));
        assert_eq!(rgb_of("#102030"), Some([16, 32, 48]));
        assert_eq!(rgb_of("#80102030"), Some([16, 32, 48]));
        assert_eq!(rgb_of("#12345"), None);
        assert_eq!(rgb_of("102030"), None);
        assert_eq!(rgb_of("#éé"), None);
    }

    #[test]
    fn mars_comes_first_then_the_rest_by_name_with_their_wallpapers() {
        let data = tempfile::tempdir().unwrap();
        let themes = data.path().join(THEMES_FOLDER);
        let wallpapers = data.path().join(WALLPAPERS_FOLDER);
        fs::create_dir_all(&themes).unwrap();
        fs::create_dir_all(&wallpapers).unwrap();
        let schemes = [
            ("nord.toml", "Nord"),
            ("mars.toml", "Mars"),
            ("amber.toml", "Amber"),
        ];
        for (file, name) in schemes {
            let text = format!("name = \"{name}\"\n[colors]\nbg = \"#000000\"\n");
            fs::write(themes.join(file), text).unwrap();
        }
        fs::write(themes.join("notes.md"), "").unwrap();
        fs::write(wallpapers.join("mars.jpg"), b"").unwrap();
        let read = read_themes(data.path()).unwrap();
        let names: Vec<&str> = read.iter().map(|theme| theme.name.as_str()).collect();
        assert_eq!(names, ["Mars", "Amber", "Nord"]);
        let mars_wallpaper = wallpapers.join("mars.jpg").display().to_string();
        assert_eq!(read[0].wallpaper.as_deref(), Some(mars_wallpaper.as_str()));
        assert_eq!(read[1].wallpaper, None);
    }
}
