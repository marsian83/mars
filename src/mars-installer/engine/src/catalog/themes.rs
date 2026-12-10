use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Component;
use std::path::Path;

use mars_install_proto::CatalogTheme;

pub const SCHEMES: &str = "/usr/share/mars/theme/schemes";
pub const WALLPAPERS: &str = "/usr/share/mars/wallpapers";
const THEME_SUFFIX: &str = ".toml";
const FIRST_THEME: &str = "mars";
const COLORS_SECTION: &str = "colors";
const NAME_KEY: &str = "name";
const WALLPAPER_KEY: &str = "default_wallpaper";
const BACKGROUND: &str = "bg";
const LIGHT_SUM: u16 = 255;

pub fn read_themes(schemes: &Path, wallpapers: &Path) -> io::Result<Vec<CatalogTheme>> {
    let mut themes = Vec::new();
    for entry in fs::read_dir(schemes)? {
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
            theme.wallpaper =
                wallpaper_named(&text).and_then(|name| wallpaper_in(wallpapers, name));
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

fn wallpaper_named(text: &str) -> Option<&str> {
    text.lines()
        .map(str::trim)
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.split_once('='))
        .find(|(key, _)| key.trim() == WALLPAPER_KEY)
        .map(|(_, value)| unquoted(value))
        .filter(|name| !name.is_empty())
}

fn wallpaper_in(folder: &Path, name: &str) -> Option<String> {
    let relative = Path::new(name);
    if !relative
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
    {
        return None;
    }
    let path = folder.join(relative);
    path.is_file().then(|| path.display().to_string())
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
        let schemes = tempfile::tempdir().unwrap();
        let wallpapers = tempfile::tempdir().unwrap();
        let named = wallpapers.path().join("marsian83/mars-wallpapers");
        fs::create_dir_all(&named).unwrap();
        fs::write(named.join("olympus-mons.jpg"), b"").unwrap();
        let mars_scheme = "name = \"Mars\"\ndefault_wallpaper = \"marsian83/mars-wallpapers/olympus-mons.jpg\"\n[colors]\nbg = \"#000000\"\n";
        fs::write(schemes.path().join("mars.toml"), mars_scheme).unwrap();
        let others = [
            ("nord.toml", "Nord", "missing.jpg"),
            (
                "amber.toml",
                "Amber",
                "../marsian83/mars-wallpapers/olympus-mons.jpg",
            ),
        ];
        for (file, name, wallpaper) in others {
            let text = format!(
                "name = \"{name}\"\ndefault_wallpaper = \"{wallpaper}\"\n[colors]\nbg = \"#000000\"\n"
            );
            fs::write(schemes.path().join(file), text).unwrap();
        }
        fs::write(schemes.path().join("notes.md"), "").unwrap();
        let read = read_themes(schemes.path(), wallpapers.path()).unwrap();
        let names: Vec<&str> = read.iter().map(|theme| theme.name.as_str()).collect();
        assert_eq!(names, ["Mars", "Amber", "Nord"]);
        let mars_wallpaper = named.join("olympus-mons.jpg").display().to_string();
        assert_eq!(read[0].wallpaper.as_deref(), Some(mars_wallpaper.as_str()));
        assert_eq!(read[1].wallpaper, None);
        assert_eq!(read[2].wallpaper, None);
    }

    #[test]
    fn the_wallpaper_is_named_before_any_section() {
        assert_eq!(
            wallpaper_named("name = \"Mars\"\ndefault_wallpaper = \"a/b.jpg\"\n"),
            Some("a/b.jpg")
        );
        assert_eq!(
            wallpaper_named("[colors]\ndefault_wallpaper = \"a/b.jpg\"\n"),
            None
        );
        assert_eq!(wallpaper_named("default_wallpaper = \"\"\n"), None);
    }
}
