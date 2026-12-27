use std::env;
use std::fs;
use std::os::unix::fs as unix_fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

use super::applying::{self, Applied};
use super::build_claim::{BuildClaim, names_being_built};
use super::catalog::{CardSource, Catalog, PointerTheme, ReadySource, Unreadable, theme_in};
use super::choice::{self, Colouring, PointerChoice, PointerSize};
use super::installed_folders;
use super::look::Look;
use super::pictures::{link_target, linked_path};
use super::trying::{self, TrialWhenAsked, TrialWrite};
use super::unpacking::{self, Layout, top_folders};
use crate::modules::theme::settings_file::{Entry, PointerSetting};
use crate::modules::theme::trial::SettingsFiles;

const LONG_AGO: Duration = Duration::from_secs(1_000_000_000);

const SAMPLE: &str = r##"
name = "Sample"
author = "alice"
repo = "alice/sample-cursors"
commit = "0123456789abcdef0123456789abcdef01234567"
license = "GPL-3.0"
order = 2

[cards]
arrow = "svg/modern/left_ptr.svg"
hand = "svg/modern/hand2.svg"
text = "svg/modern/xterm.svg"

[[colours]]
id = "classic"
name = "Classic"
dot = ["#000000", "#ffffff"]
svgs = "svg/modern"
fill = "#000000"
outline = "#FFFFFF"
ring = "#FF8300"
ready = "https://github.com/alice/sample-cursors/releases/download/v1/Sample-Classic.tar.xz"
ready_path = "Sample-Classic/cursors"

[[colours]]
id = "dark"
name = "Dark"
dot = ["#111111", "#EEEEEE"]
svgs = "theme/dark"
ready_path = "dist-dark/cursors"

[colours.cards]
arrow = "theme/dark/default.svg"
hand = "theme/dark/pointer.svg"
text = "theme/dark/text.svg"
"##;

const BITMAPS_ONLY: &str = r##"
name = "Bitmaps"
author = "bob"
repo = "bob/bitmaps"
commit = "89abcdef0123456789abcdef0123456789abcdef"
license = "GPL-2.0"
order = 1

[[colours]]
id = "night"
name = "Night"
dot = ["#1E1E2E", "#CDD6F4"]
ready = "https://github.com/bob/bitmaps/releases/download/v2/night.zip"
ready_path = "night/cursors"
"##;

fn sample() -> PointerTheme {
    theme_in(SAMPLE, "sample".into(), None).unwrap()
}

fn bitmaps_only() -> PointerTheme {
    theme_in(BITMAPS_ONLY, "bitmaps".into(), None).unwrap()
}

fn catalog() -> Catalog {
    Catalog::of(vec![sample(), bitmaps_only()])
}

fn refusal(text: &str) -> String {
    match theme_in(text, "broken".into(), None) {
        Ok(_) => panic!("read a broken theme"),
        Err(Unreadable::Toml(error)) => error.to_string(),
        Err(Unreadable::Wrong(what)) => what,
    }
}

#[test]
fn a_catalog_file_reads_with_its_colours_and_cards() {
    let theme = sample();
    assert_eq!(theme.name, "Sample");
    assert_eq!(theme.author, "alice");
    assert_eq!(theme.order, 2);
    let classic = theme.colour("classic").unwrap();
    assert_eq!(classic.dot[1].as_str(), "#FFFFFF", "hex is kept upper case");
    let recolouring = classic.recolouring.as_ref().unwrap();
    assert_eq!(recolouring.fill.as_str(), "#000000");
    assert_eq!(recolouring.ring.as_str(), "#FF8300");
    assert!(
        matches!(&classic.ready, ReadySource::Release { path, .. } if path == "Sample-Classic/cursors")
    );
    let dark = theme.colour("dark").unwrap();
    assert_eq!(dark.recolouring, None);
    assert_eq!(
        dark.ready,
        ReadySource::InRepo {
            path: "dist-dark/cursors".into()
        }
    );
    assert_eq!(theme.recolouring_colour().unwrap().id, "classic");
    assert_eq!(
        theme.card_sources(dark).unwrap()[0],
        CardSource::InRepo("theme/dark/default.svg".into())
    );
    assert_eq!(
        theme.raw_file("svg/modern/left ptr.svg"),
        "https://raw.githubusercontent.com/alice/sample-cursors/0123456789abcdef0123456789abcdef01234567/svg/modern/left%20ptr.svg"
    );
    assert_eq!(
        theme.repo_archive(),
        "https://codeload.github.com/alice/sample-cursors/tar.gz/0123456789abcdef0123456789abcdef01234567"
    );
}

#[test]
fn a_theme_without_drawings_has_no_card_drawings() {
    let theme = bitmaps_only();
    assert_eq!(theme.card_sources(theme.first_colour()), None);
    assert_eq!(theme.recolouring_colour(), None);
}

#[test]
fn a_ring_without_an_outline_defaults_to_the_outline() {
    let text = SAMPLE.replace("ring = \"#FF8300\"\n", "");
    let theme = theme_in(&text, "sample".into(), None).unwrap();
    let recolouring = theme.first_colour().recolouring.clone().unwrap();
    assert_eq!(recolouring.ring, recolouring.outline);
}

#[test]
fn broken_catalog_files_are_refused_with_what_is_wrong() {
    assert!(
        refusal(&SAMPLE.replace("0123456789abcdef0123456789abcdef01234567", "main"))
            .contains("commit")
    );
    assert!(refusal(&SAMPLE.replace("fill = \"#000000\"\n", "")).contains("fill and outline"));
    assert!(
        refusal(&SAMPLE.replace("dot = [\"#111111\", \"#EEEEEE\"]", "dot = [\"#111111\"]"))
            .contains("dot")
    );
    assert!(refusal(&SAMPLE.replace("https://github.com", "http://github.com")).contains("https"));
    assert!(
        refusal(&SAMPLE.replace("ready_path = \"dist-dark/cursors\"\n", "")).contains("ready_path")
    );
    assert!(matches!(
        theme_in("name = \"x\"\n[[colours\n", "broken".into(), None),
        Err(Unreadable::Toml(_))
    ));
}

#[test]
fn the_catalog_lists_themes_by_their_order() {
    let listing = catalog().listing();
    assert_eq!(listing[0]["id"], "bitmaps");
    assert_eq!(listing[1]["id"], "sample");
    assert_eq!(
        listing[1]["colours"][0],
        json!({"id": "classic", "name": "Classic", "dot": ["#000000", "#FFFFFF"]})
    );
}

#[test]
fn an_empty_setting_means_bibata_classic_at_32_px() {
    let choice = PointerChoice::from_setting(&PointerSetting::default());
    assert_eq!(choice.theme, "bibata-modern");
    assert_eq!(choice.colouring, Colouring::Listed("classic".into()));
    assert_eq!(choice.size, PointerSize::DEFAULT);
    assert_eq!(choice.size.px(), 32);
}

#[test]
fn a_setting_out_of_range_or_half_custom_falls_back_to_the_defaults() {
    let choice = PointerChoice::from_setting(&PointerSetting {
        theme: Some("sample".into()),
        colour: Some("custom".into()),
        fill: Some("#112233".into()),
        outline: None,
        size: Some(200),
    });
    assert_eq!(choice.theme, "sample");
    assert_eq!(choice.colouring, Colouring::Listed("classic".into()));
    assert_eq!(choice.size.px(), 32);
}

#[test]
fn a_custom_setting_round_trips_through_its_entries() {
    let setting = PointerSetting {
        theme: Some("sample".into()),
        colour: Some("custom".into()),
        fill: Some("#112233".into()),
        outline: Some("#ffffff".into()),
        size: Some(48),
    };
    let choice = PointerChoice::from_setting(&setting);
    let entries = choice.entries();
    assert!(entries.contains(&("fill", Entry::Text("#112233".into()))));
    assert!(entries.contains(&("outline", Entry::Text("#FFFFFF".into()))));
    assert!(entries.contains(&("size", Entry::Integer(48))));
    assert_eq!(
        choice.as_json(),
        json!({"theme": "sample", "colour": "custom", "fill": "#112233", "outline": "#FFFFFF", "size": 48})
    );
    let listed = PointerChoice::default();
    assert!(listed.entries().contains(&("fill", Entry::Absent)));
}

#[test]
fn a_try_keeps_what_it_does_not_name() {
    let catalog = catalog();
    let base = PointerChoice {
        theme: "sample".into(),
        colouring: Colouring::Listed("dark".into()),
        size: PointerSize::from_px(32).unwrap(),
    };
    let bigger = base.tried(&json!({"size": 48}), &catalog).unwrap();
    assert_eq!(bigger.colouring, base.colouring);
    assert_eq!(bigger.size.px(), 48);
    let rounded = base.tried(&json!({"size": 47.6}), &catalog).unwrap();
    assert_eq!(rounded.size.px(), 48);
    let custom = base
        .tried(
            &json!({"colour": "custom", "fill": "#ff0000", "outline": "#00ff00"}),
            &catalog,
        )
        .unwrap();
    let more_red = custom.tried(&json!({"fill": "#aa0000"}), &catalog).unwrap();
    let Colouring::Custom(colours) = &more_red.colouring else {
        panic!("a fill alone keeps the custom outline");
    };
    assert_eq!(colours.fill.as_str(), "#AA0000");
    assert_eq!(colours.outline.as_str(), "#00FF00");
}

#[test]
fn another_theme_without_the_colour_starts_on_its_first() {
    let catalog = catalog();
    let base = PointerChoice {
        theme: "sample".into(),
        colouring: Colouring::Listed("dark".into()),
        size: PointerSize::DEFAULT,
    };
    let moved = base.tried(&json!({"theme": "bitmaps"}), &catalog).unwrap();
    assert_eq!(moved.colouring, Colouring::Listed("night".into()));
}

#[test]
fn a_wrong_try_says_why() {
    let catalog = catalog();
    let base = PointerChoice {
        theme: "sample".into(),
        colouring: Colouring::Listed("classic".into()),
        size: PointerSize::DEFAULT,
    };
    let code = |args: Value| base.tried(&args, &catalog).unwrap_err().code;
    assert_eq!(code(json!({"theme": "nope"})), "not_found");
    assert_eq!(code(json!({"colour": "pink"})), "not_found");
    assert_eq!(code(json!({"size": 23})), "bad_request");
    assert_eq!(code(json!({"size": 97})), "bad_request");
    assert_eq!(code(json!({"size": "big"})), "bad_request");
    assert_eq!(
        code(json!({"fill": "red", "outline": "#000000"})),
        "bad_request"
    );
    assert_eq!(
        code(json!({"colour": "custom", "fill": "#000000"})),
        "bad_request"
    );
    assert_eq!(
        code(
            json!({"theme": "bitmaps", "colour": "custom", "fill": "#000000", "outline": "#FFFFFF"})
        ),
        "bad_request"
    );
}

#[test]
fn the_published_size_limits_are_what_a_try_accepts() {
    let limits = PointerSize::limits_json();
    let smallest = limits["smallest"].as_i64().unwrap();
    let largest = limits["largest"].as_i64().unwrap();
    assert!(smallest < largest);
    let unset = PointerChoice::default().size.px();
    assert_eq!(limits["default"], unset);
    assert!((smallest..=largest).contains(&i64::from(unset)));
    for accepted in [smallest, largest] {
        assert_eq!(
            choice::size_asked(&json!(accepted)).unwrap().px(),
            u32::try_from(accepted).unwrap()
        );
    }
    for refused in [smallest - 1, largest + 1] {
        assert!(choice::size_asked(&json!(refused)).is_err(), "{refused}");
    }
}

#[test]
fn the_install_name_follows_the_theme_and_colours_but_not_the_size() {
    let catalog = catalog();
    let choice = PointerChoice {
        theme: "sample".into(),
        colouring: Colouring::Listed("classic".into()),
        size: PointerSize::from_px(48).unwrap(),
    };
    let name = Look::exact(&catalog, &choice).unwrap().install_name();
    assert!(name.starts_with("mars-pointer-"), "{name}");
    assert_eq!(name.len(), "mars-pointer-".len() + 8);
    assert_eq!(Look::exact(&catalog, &choice).unwrap().install_name(), name);
    let smaller = PointerChoice {
        size: PointerSize::from_px(24).unwrap(),
        ..choice.clone()
    };
    assert_eq!(
        Look::exact(&catalog, &smaller).unwrap().install_name(),
        name,
        "a size change keeps the installed pointer and redraws its Xcursor pictures"
    );
    let dark = PointerChoice {
        colouring: Colouring::Listed("dark".into()),
        ..choice.clone()
    };
    assert_ne!(Look::exact(&catalog, &dark).unwrap().install_name(), name);
    let custom = choice
        .tried(&json!({"fill": "#000000", "outline": "#FFFFFF"}), &catalog)
        .unwrap();
    assert_ne!(
        Look::exact(&catalog, &custom).unwrap().install_name(),
        name,
        "custom colours equal to a listed colour still name their own pointer"
    );
}

#[test]
fn a_choice_the_catalog_lost_falls_back_in_effect() {
    let catalog = catalog();
    let gone = PointerChoice {
        theme: "sample".into(),
        colouring: Colouring::Listed("pink".into()),
        size: PointerSize::DEFAULT,
    };
    assert_eq!(Look::exact(&catalog, &gone), None);
    let look = Look::in_effect(&catalog, &gone).unwrap();
    assert_eq!(look.choice.colouring, Colouring::Listed("classic".into()));
    let unknown_theme = PointerChoice {
        theme: "gone".into(),
        ..gone
    };
    assert_eq!(
        Look::in_effect(&catalog, &unknown_theme).unwrap().theme.id,
        "bitmaps"
    );
}

#[test]
fn the_applied_line_round_trips() {
    let applied = Applied {
        name: "mars-pointer-0a1b2c3d".into(),
        size: PointerSize::from_px(32).unwrap(),
    };
    assert_eq!(applied.line(), "mars-pointer-0a1b2c3d 32\n");
    assert_eq!(Applied::parsed(&applied.line()), Some(applied));
    assert_eq!(Applied::parsed("mars-pointer-0a1b2c3d"), None);
    assert_eq!(Applied::parsed("mars-pointer-0a1b2c3d 300"), None);
}

fn scratch(name: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!("mars-pointer-{name}-{}", std::process::id()));
    fs::remove_dir_all(&dir).ok();
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn names_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn only_other_mars_pointer_folders_are_swept() {
    let icons = scratch("sweep");
    for name in [
        "mars-pointer-aaaaaaaa",
        "mars-pointer-bbbbbbbb",
        "mars-pointer-cccccccc",
        ".mars-pointer-dddddddd.0a1b2c3d.building",
        ".mars-pointer-eeeeeeee.4e5f6a7b.building",
        "Adwaita",
        "default",
    ] {
        fs::create_dir_all(icons.join(name).join("cursors")).unwrap();
    }
    fs::write(icons.join("mars-pointer-file"), "").unwrap();
    let kept = vec![
        "mars-pointer-aaaaaaaa".to_string(),
        "mars-pointer-bbbbbbbb".to_string(),
    ];
    let removed = installed_folders::installed_swept(&icons, &kept).unwrap();
    assert_eq!(removed, [icons.join("mars-pointer-cccccccc")]);
    let building = vec!["mars-pointer-eeeeeeee".to_string()];
    let removed = installed_folders::unfinished_swept(&icons, &building).unwrap();
    assert_eq!(
        removed,
        [icons.join(".mars-pointer-dddddddd.0a1b2c3d.building")]
    );
    assert_eq!(
        names_in(&icons),
        [
            ".mars-pointer-eeeeeeee.4e5f6a7b.building",
            "Adwaita",
            "default",
            "mars-pointer-aaaaaaaa",
            "mars-pointer-bbbbbbbb",
            "mars-pointer-file"
        ]
    );
    fs::remove_dir_all(&icons).unwrap();
}

#[test]
fn leftover_work_goes_but_a_running_build_keeps_its_own() {
    let work = scratch("work");
    for name in [
        "mars-pointer-aaaaaaaa.0123456789abcdef",
        "mars-pointer-bbbbbbbb.fedcba9876543210",
        "pictures-0123456789abcdef",
    ] {
        fs::create_dir_all(work.join(name).join("repo")).unwrap();
    }
    let building = vec!["mars-pointer-bbbbbbbb".to_string()];
    installed_folders::work_swept(&work, &building).unwrap();
    assert_eq!(names_in(&work), ["mars-pointer-bbbbbbbb.fedcba9876543210"]);
    fs::remove_dir_all(&work).unwrap();
}

#[tokio::test]
async fn a_second_build_of_a_name_waits_for_the_first() {
    let name = "mars-pointer-c1a1c1a1";
    let first = BuildClaim::claimed(name).await;
    assert!(names_being_built().iter().any(|built| built == name));
    let second = tokio::spawn(BuildClaim::claimed(name));
    tokio::task::yield_now().await;
    assert!(!second.is_finished());

    drop(first);
    let second = second.await.unwrap();

    assert!(names_being_built().iter().any(|built| built == name));
    drop(second);
    assert!(!names_being_built().iter().any(|built| built == name));
}

#[test]
fn a_chosen_theme_missing_from_the_catalog_names_no_look() {
    let catalog = catalog();
    let missing = PointerChoice {
        theme: "gone".into(),
        ..PointerChoice::default()
    };
    assert_eq!(Look::chosen(&catalog, &missing), None);
    let lost_colour = PointerChoice {
        theme: "sample".into(),
        colouring: Colouring::Listed("pink".into()),
        size: PointerSize::DEFAULT,
    };
    assert_eq!(
        Look::chosen(&catalog, &lost_colour)
            .unwrap()
            .choice
            .colouring,
        Colouring::Listed("classic".into())
    );
}

fn trial_files(name: &str) -> SettingsFiles {
    let dir = scratch(name);
    fs::write(dir.join("settings.toml"), "[pointer]\ntheme = \"sample\"\n").unwrap();
    SettingsFiles {
        saved: dir.join("settings.toml"),
        trial: dir.join("trial-settings.toml"),
    }
}

fn dark_entries() -> Vec<(&'static str, Entry)> {
    PointerChoice {
        theme: "sample".into(),
        colouring: Colouring::Listed("dark".into()),
        size: PointerSize::DEFAULT,
    }
    .entries()
}

#[test]
fn a_try_whose_trial_ended_meanwhile_writes_nothing() {
    let files = trial_files("trial-ended");
    let written =
        trying::written_if_still_trying(&files, &dark_entries(), TrialWhenAsked::Open).unwrap();
    assert_eq!(written, TrialWrite::TrialEnded);
    assert!(!files.trial.exists());
    fs::remove_dir_all(files.saved.parent().unwrap()).unwrap();
}

#[test]
fn a_try_writes_into_the_trial_it_found_or_starts_one() {
    let files = trial_files("trial-written");
    let written =
        trying::written_if_still_trying(&files, &dark_entries(), TrialWhenAsked::Closed).unwrap();
    assert_eq!(written, TrialWrite::Written);
    let tried = fs::read_to_string(&files.trial).unwrap();
    assert!(tried.contains("colour = \"dark\""), "{tried}");
    let written =
        trying::written_if_still_trying(&files, &dark_entries(), TrialWhenAsked::Open).unwrap();
    assert_eq!(written, TrialWrite::Written);
    fs::remove_dir_all(files.saved.parent().unwrap()).unwrap();
}

#[tokio::test]
async fn the_default_theme_never_writes_through_a_link_into_another_theme() {
    let icons = scratch("default-link");
    let other = icons.join("Other");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("index.theme"), "[Icon Theme]\nName=Other\n").unwrap();
    unix_fs::symlink(&other, icons.join("default")).unwrap();
    let file = icons.join("default/index.theme");

    applying::default_theme_written(&file, "mars-pointer-aaaaaaaa")
        .await
        .unwrap();

    assert_eq!(
        fs::read_to_string(other.join("index.theme")).unwrap(),
        "[Icon Theme]\nName=Other\n"
    );
    assert!(
        !fs::symlink_metadata(icons.join("default"))
            .unwrap()
            .is_symlink()
    );
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "[Icon Theme]\nInherits=mars-pointer-aaaaaaaa\n"
    );
    fs::remove_dir_all(&icons).unwrap();
}

#[tokio::test]
async fn unpacked_files_are_dated_when_unpacked() {
    let dir = scratch("unpack-dates");
    let source = dir.join("source");
    fs::create_dir_all(source.join("svg")).unwrap();
    let drawing = source.join("svg/left_ptr.svg");
    fs::write(&drawing, "<svg/>").unwrap();
    let long_ago = SystemTime::UNIX_EPOCH + LONG_AGO;
    fs::File::options()
        .write(true)
        .open(&drawing)
        .unwrap()
        .set_modified(long_ago)
        .unwrap();
    let archive = dir.join("sample.tar");
    let packed = Command::new("bsdtar")
        .arg("-cf")
        .arg(&archive)
        .arg("-C")
        .arg(&source)
        .arg("svg")
        .status()
        .unwrap();
    assert!(packed.success());
    let into = dir.join("unpacked");

    unpacking::unpacked(&archive, &into, &["svg".to_string()], Layout::AsListed)
        .await
        .unwrap();

    let unpacked_at = fs::metadata(into.join("svg/left_ptr.svg"))
        .unwrap()
        .modified()
        .unwrap();
    assert!(unpacked_at > long_ago + Duration::from_secs(1));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_raw_symlink_is_followed_inside_the_repo() {
    assert_eq!(
        link_target("../groups/left_ptr.svg"),
        Some("../groups/left_ptr.svg")
    );
    assert_eq!(
        link_target("<svg xmlns=\"http://www.w3.org/2000/svg\"/>"),
        None
    );
    assert_eq!(
        linked_path("svg/modern/left_ptr.svg", "../groups/left_ptr.svg").as_deref(),
        Some("svg/groups/left_ptr.svg")
    );
    assert_eq!(
        linked_path("svg/hand2.svg", "./pointer.svg").as_deref(),
        Some("svg/pointer.svg")
    );
    assert_eq!(linked_path("svg/a.svg", "../../b.svg"), None);
}

#[test]
fn the_folders_to_unpack_are_the_top_folders_once() {
    assert_eq!(
        top_folders(["svg/modern", "svg/original", "./dist-dark/cursors"].into_iter()),
        ["dist-dark", "svg"]
    );
    assert_eq!(
        top_folders(["Repo-0123abc/", "Repo-0123abc/svg"].into_iter()),
        ["Repo-0123abc"]
    );
}
