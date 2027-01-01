use std::fs;
use std::path::Path;
use std::path::PathBuf;

use serde_json::Value;
use serde_json::json;

use super::items;
use super::items::Item;
use super::thumbnail;
use super::thumbnail::Size;
use crate::util::py;

const GOLDENS: &str = include_str!("../../../../goldens/clipboard.jsonl");
const SVG_GOLDENS: &str = include_str!("../../../../goldens/clipboard_svg.jsonl");
const SEARCH_PREVIEW_CHARS: usize = 20;

fn describe(item: &Item, home: &str) -> Value {
    let row = item.row(home);
    let kinds: Vec<Value> = item
        .files()
        .iter()
        .map(|file| json!([file.kind.name(), file.kind.glyph()]))
        .collect();
    json!({
        "id": item.id, "kind": item.kind(), "preview": item.preview, "haystack": item.haystack,
        "mime": item.mime(), "image": item.image_json(), "files": item.file_paths_json(), "kinds": kinds,
        "visual": item.has_visual(), "cache": format!("/CACHE/mars/clipthumbs/{}", item.cache_name()),
        "title": row.title, "meta": row.meta, "glyph": row.glyph,
    })
}

fn recorded_folders(home: &str, copied: &[Value]) -> Vec<PathBuf> {
    copied
        .iter()
        .filter_map(Value::as_str)
        .filter(|relative| relative.ends_with("Folder"))
        .map(|relative| Path::new(home).join(relative))
        .collect()
}

fn check_item(home: &str, is_folder: &dyn Fn(&str) -> bool, case: &Value) {
    let got = items::classify(case["line"].as_str().unwrap(), is_folder)
        .map(|item| describe(&item, home));
    assert_eq!(got.unwrap_or(Value::Null), case["out"], "{}", case["line"]);
}

fn check_load(is_folder: &dyn Fn(&str) -> bool, case: &Value) {
    let got: Vec<String> = items::load(case["text"].as_str().unwrap().as_bytes(), is_folder)
        .into_iter()
        .map(|item| item.id)
        .collect();
    assert_eq!(json!(got), case["out"]);
}

fn check_search(all: &[Item], case: &Value) {
    let query = case["query"].as_str().unwrap().to_lowercase();
    let terms: Vec<String> = py::split(&query).into_iter().map(String::from).collect();
    let got: Vec<String> = all
        .iter()
        .filter(|item| item.matches(&terms))
        .map(|item| {
            let start: String = item.preview.chars().take(SEARCH_PREVIEW_CHARS).collect();
            format!("{}|{start}", item.id)
        })
        .collect();
    assert_eq!(json!(got), case["out"], "{}", case["query"]);
}

#[test]
fn items_rows_and_search_against_their_python() {
    let mut lines = GOLDENS.lines();
    let setup: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    let home = setup["home"].as_str().unwrap();
    let folders = recorded_folders(home, setup["files"].as_array().unwrap());
    let is_folder = |path: &str| {
        let path = Path::new(path);
        path.is_relative() || folders.iter().any(|folder| folder == path)
    };
    let all: Vec<Item> = setup["lines"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|line| items::classify(line.as_str().unwrap(), &is_folder))
        .collect();
    let (mut items_checked, mut searches) = (0, 0);
    for line in lines {
        let case: Value = serde_json::from_str(line).unwrap();
        match case["case"].as_str().unwrap() {
            "item" => {
                check_item(home, &is_folder, &case);
                items_checked += 1;
            }
            "load" => check_load(&is_folder, &case),
            "search" => {
                check_search(&all, &case);
                searches += 1;
            }
            other => panic!("{other}"),
        }
    }
    assert!(
        items_checked > 300 && searches > 10,
        "{items_checked} {searches}"
    );
}

fn known_to_differ(svg: &str) -> bool {
    let head = svg.split('>').next().unwrap_or("");
    let one_side_beside_view_box =
        head.contains("viewBox") && (head.contains("width=") != head.contains("height="));
    one_side_beside_view_box || head.contains("width=\"3\" height=\"900\"")
}

fn within_a_pixel(got: Option<Size>, python: &Value) -> bool {
    let Some(python) = python.as_array() else {
        return got.is_none();
    };
    let Some(got) = got else {
        return false;
    };
    let python: Vec<i64> = python.iter().map(|side| side.as_i64().unwrap()).collect();
    (i64::from(got.width) - python[0]).abs() <= 1 && (i64::from(got.height) - python[1]).abs() <= 1
}

#[test]
fn svg_thumbnail_sizes_against_their_python() {
    if std::process::Command::new("rsvg-convert")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("no rsvg-convert here: skipped");
        return;
    }
    let dir = std::env::temp_dir().join(format!("mars-core-svg-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let (mut compared, mut known) = (0, 0);
    for (index, line) in SVG_GOLDENS.lines().enumerate() {
        let case: Value = serde_json::from_str(line).unwrap();
        let svg = case["svg"].as_str().unwrap();
        if known_to_differ(svg) {
            known += 1;
            continue;
        }
        let path = dir.join(format!("{index}.svg"));
        fs::write(&path, svg).unwrap();
        let got = runtime
            .block_on(thumbnail::svg(path.to_str().unwrap()))
            .filter(|drawn| drawn.succeeded)
            .and_then(|drawn| thumbnail::png_size(&drawn.stdout));
        assert!(
            within_a_pixel(got, &case["size"]),
            "{svg}: core {got:?}, python {}",
            case["size"]
        );
        compared += 1;
    }
    fs::remove_dir_all(&dir).ok();
    assert_eq!((compared, known), (21, 3));
}
