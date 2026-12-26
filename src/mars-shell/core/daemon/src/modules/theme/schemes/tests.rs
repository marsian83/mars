use std::env;

use super::*;

const NORD: &str = r##"name = "Nord"
tags = ["cool"]
wallpapers = ["linuxdotexe/nordic-wallpapers"]

[syntax]
keyword = "#81A1C1"
string  = "#a3be8c"

[colors]
bg         = "#2E3440"
bg_alt     = "#3B4252"
surface    = "#434C5E"
overlay    = "#4C566A"
fg         = "#d8dee9"
fg_alt     = "#E5E9F0"
fg_bright  = "#ECEFF4"
teal       = "#8FBCBB"
accent     = "#88C0D0"
accent_alt = "#81A1C1"
accent_dim = "#5E81AC"
comment    = "#7184AA"
red        = "#BF616A"
orange     = "#D08770"
yellow     = "#EBCB8B"
green      = "#A3BE8C"
purple     = "#B48EAD"
"##;

fn source(name: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!("mars-schemes-{}-{name}", std::process::id()));
    fs::remove_dir_all(&dir).ok();
    fs::create_dir_all(schemes_dir(&dir)).unwrap();
    fs::write(
        dir.join(BASE_FILE),
        "default = \"nord\"\nrecolour = [\"dharmx/walls\"]\n",
    )
    .unwrap();
    fs::write(schemes_dir(&dir).join("nord.toml"), NORD).unwrap();
    dir
}

#[test]
fn broken_files_are_skipped_and_the_rest_sorted_by_name() {
    let dir = source("listing");
    let ayu = NORD
        .replace("Nord", "ayu Dark")
        .replace("wallpapers = [\"linuxdotexe/nordic-wallpapers\"]\n", "");
    fs::write(schemes_dir(&dir).join("ayu-dark.toml"), ayu).unwrap();
    fs::write(
        schemes_dir(&dir).join("half.toml"),
        "name = \"Half\"\n[colors]\nbg = \"#000000\"\n",
    )
    .unwrap();
    fs::write(schemes_dir(&dir).join("typo.toml"), "name = \"Typo\n").unwrap();
    for (id, extra) in [
        ("missing", "[accents]\nsky = \"Sky\""),
        (
            "invalid",
            "sky-blue = \"#89DCEB\"\n[accents]\nsky-blue = \"Sky Blue\"",
        ),
        ("reserved", "[accents]\naccent = \"Default\""),
    ] {
        fs::write(
            schemes_dir(&dir).join(format!("{id}.toml")),
            format!("{NORD}{extra}\n"),
        )
        .unwrap();
    }
    fs::write(schemes_dir(&dir).join("notes.txt"), "not a scheme").unwrap();
    let listing = listing(&dir);
    let ids: Vec<&str> = listing["schemes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|scheme| scheme["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["ayu-dark", "nord"]);
    assert_eq!(listing["recolour"], json!(["dharmx/walls"]));
    let nord = &listing["schemes"][1];
    assert_eq!(nord["colors"]["fg"], "#D8DEE9");
    assert_eq!(nord["palette"].as_array().unwrap().len(), ROLES.len());
    assert_eq!(nord["palette"][8], "#88C0D0");
    assert_eq!(nord["wallpapers"], json!(["linuxdotexe/nordic-wallpapers"]));
    assert_eq!(listing["schemes"][0]["wallpapers"], json!([]));
    assert_eq!(nord["tags"], json!(["cool"]));
    assert_eq!(
        nord["syntax"],
        json!({"keyword": "#81A1C1", "string": "#A3BE8C"})
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_chosen_accent_takes_the_accent_place_in_the_palette() {
    let dir = source("palette");
    let green = ThemeChoice {
        scheme: None,
        accent: Some("green".into()),
    };
    let palette = palette_of(&dir, &green).unwrap();
    assert_eq!(palette[8], "#A3BE8C");
    assert_eq!(palette[0], "#2E3440");
    let unknown = ThemeChoice {
        scheme: Some("solar".into()),
        accent: None,
    };
    assert!(matches!(
        palette_of(&dir, &unknown),
        Err(SchemeError::NotFound(_))
    ));
    fs::remove_dir_all(&dir).unwrap();
}
