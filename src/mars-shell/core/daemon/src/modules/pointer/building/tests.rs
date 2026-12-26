use std::env;
use std::fs;
use std::os::unix::fs as unix_fs;
use std::path::{Path, PathBuf};

use super::workbench::Workbench;
use super::*;

const SIDE: u32 = 16;
const OPAQUE_BLACK: u32 = 0xff00_0000;
const CENTRE_SQUARE_SVG: &str = r##"<svg width="16" height="16" viewBox="0 0 16 16" xmlns="http://www.w3.org/2000/svg"><rect x="4" y="4" width="8" height="8" fill="#00FF00"/></svg>"##;
const CORNER_SQUARE_SVG: &str = r##"<svg width="16" height="16" viewBox="0 0 16 16" xmlns="http://www.w3.org/2000/svg"><rect x="0" y="0" width="6" height="6" fill="#00FF00"/></svg>"##;
const LEFT_HALF_SVG: &str = r##"<svg width="16" height="16" viewBox="0 0 16 16" xmlns="http://www.w3.org/2000/svg"><rect x="0" y="0" width="8" height="16" fill="#00FF00"/></svg>"##;

fn scratch(name: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!(
        "mars-pointer-building-{}-{name}",
        std::process::id()
    ));
    fs::remove_dir_all(&dir).ok();
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn centre_square(x: u32, y: u32) -> bool {
    (4..12).contains(&x) && (4..12).contains(&y)
}

fn left_half(x: u32, _y: u32) -> bool {
    x < 8
}

fn xcursor_bytes(frames: &[fn(u32, u32) -> bool]) -> Vec<u8> {
    let count = u32::try_from(frames.len()).unwrap();
    let mut words = vec![u32::from_le_bytes(*b"Xcur"), 16, 0x0001_0000, count];
    let chunk_words = 9 + SIDE * SIDE;
    for index in 0..count {
        words.extend([0xfffd_0002, SIDE, 16 + 12 * count + index * chunk_words * 4]);
    }
    for covered in frames {
        words.extend([36, 0xfffd_0002, SIDE, 1, SIDE, SIDE, 8, 8, 50]);
        for y in 0..SIDE {
            for x in 0..SIDE {
                words.push(if covered(x, y) { OPAQUE_BLACK } else { 0 });
            }
        }
    }
    words.into_iter().flat_map(u32::to_le_bytes).collect()
}

fn ready_folder(dir: &Path, frames: &[fn(u32, u32) -> bool]) -> PathBuf {
    let cursors = dir.join("ready");
    fs::create_dir_all(&cursors).unwrap();
    fs::write(cursors.join("left_ptr"), xcursor_bytes(frames)).unwrap();
    unix_fs::symlink("left_ptr", cursors.join("default")).unwrap();
    cursors
}

fn drawings_folder(dir: &Path, files: &[(&str, &str)]) -> PathBuf {
    let drawings = dir.join("drawings");
    for (name, svg) in files {
        let path = drawings.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, svg).unwrap();
    }
    fs::create_dir_all(&drawings).unwrap();
    drawings
}

fn request(drawings: Option<PathBuf>, ready: ReadyMade) -> BuildRequest {
    BuildRequest {
        name: "mars-pointer-test".to_string(),
        drawings,
        ready,
        recolour: None,
        size: 24,
    }
}

fn built(dir: &Path, request: &BuildRequest) -> PathBuf {
    let into = dir.join("icons").join(&request.name);
    fs::create_dir_all(into.parent().unwrap()).unwrap();
    build(request, &into).unwrap();
    into
}

fn packed_files_hold(theme: &Path, shape: &str, file: &str) -> bool {
    let packed = fs::read(theme.join("hyprcursors").join(format!("{shape}.hlc"))).unwrap();
    packed
        .windows(file.len())
        .any(|window| window == file.as_bytes())
}

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn nominal_sizes(xcursor: &[u8]) -> Vec<u32> {
    let count = usize::try_from(word(xcursor, 12)).unwrap();
    (0..count)
        .map(|index| word(xcursor, 16 + 12 * index + 4))
        .collect()
}

#[test]
fn malformed_pointer_files_do_not_expand_past_their_image_data() {
    let mut repeated = xcursor_bytes(&[centre_square, left_half]);
    let first = word(&repeated, 24);
    repeated[36..40].copy_from_slice(&first.to_le_bytes());
    repeated.truncate(40 + 36 + 4 * usize::try_from(SIDE * SIDE).unwrap());
    assert!(!valid_xcursor(&repeated));
    for (offset, value) in [(12, u32::MAX), (24, u32::MAX), (44, u32::MAX), (52, SIDE)] {
        let mut malformed = xcursor_bytes(&[centre_square]);
        malformed[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        assert!(!valid_xcursor(&malformed));
    }
}

#[test]
fn preview_follows_sibling_aliases_but_never_an_outside_file() {
    let dir = scratch("outside-link");
    let ready = ready_folder(&dir, &[centre_square]);
    fs::write(dir.join("elsewhere"), xcursor_bytes(&[left_half])).unwrap();
    unix_fs::symlink("../elsewhere", ready.join("hand2")).unwrap();
    assert!(largest_png(&ready.join("default")).is_ok());
    assert!(matches!(
        largest_png(&ready.join("hand2")),
        Err(BuildError::BadShapeName)
    ));
}

#[test]
fn a_tiny_nominal_size_cannot_expand_a_bitmap_without_limit() {
    let dir = scratch("huge-rescale");
    let ready = ready_folder(&dir, &[centre_square]);
    let mut file = fs::read(ready.join("left_ptr")).unwrap();
    file[20..24].copy_from_slice(&1_u32.to_le_bytes());
    file[36..40].copy_from_slice(&1_u32.to_le_bytes());
    fs::write(ready.join("left_ptr"), file).unwrap();
    let mut wanted = request(None, ReadyMade::Xcursors(ready));
    wanted.size = 96;
    assert!(matches!(
        build(&wanted, &dir.join("theme")),
        Err(BuildError::TooLarge)
    ));
}

fn first_image_spot(xcursor: &[u8]) -> [u32; 2] {
    let position = usize::try_from(word(xcursor, 16 + 8)).unwrap();
    [word(xcursor, position + 24), word(xcursor, position + 28)]
}

#[test]
fn recoloured_replaces_each_stand_in_and_nothing_else() {
    let recolour = Recolour {
        fill: Rgb {
            red: 0x11,
            green: 0x22,
            blue: 0x33,
        },
        outline: Rgb {
            red: 0xaa,
            green: 0xbb,
            blue: 0xcc,
        },
        ring: Rgb {
            red: 0x01,
            green: 0x02,
            blue: 0x03,
        },
    };
    let svg = r##"<path fill="#00ff00" stroke="#0000FF"/><circle fill="#FF0000"/><rect fill="#F05024" stroke="#00FF00AA"/>"##;
    assert_eq!(
        recoloured(svg, &recolour),
        r##"<path fill="#112233" stroke="#aabbcc"/><circle fill="#010203"/><rect fill="#F05024" stroke="#00FF00AA"/>"##
    );
}

#[test]
fn stand_ins_need_both_fill_and_outline() {
    assert!(holds_stand_ins(
        r##"<path fill="#00FF00" stroke="#0000ff"/>"##
    ));
    assert!(!holds_stand_ins(
        r##"<path fill="#00FF00" stroke="#FFFFFF"/>"##
    ));
    assert!(!holds_stand_ins(
        r##"<path fill="#000000" stroke="#0000FF"/>"##
    ));
}

#[test]
fn matching_drawing_is_used_and_xcursors_come_at_size_and_double() {
    let dir = scratch("matching");
    let ready = ready_folder(&dir, &[centre_square]);
    let drawings = drawings_folder(&dir, &[("left_ptr.svg", CENTRE_SQUARE_SVG)]);
    let theme = built(&dir, &request(Some(drawings), ReadyMade::Xcursors(ready)));

    assert!(packed_files_hold(&theme, "left_ptr", "frame-1.svg"));
    let index = fs::read_to_string(theme.join("index.theme")).unwrap();
    assert!(index.contains("Name=mars-pointer-test"));
    assert!(
        fs::read_to_string(theme.join("manifest.hl"))
            .unwrap()
            .contains("mars-pointer-test")
    );
    let xcursor = fs::read(theme.join("cursors/left_ptr")).unwrap();
    assert_eq!(nominal_sizes(&xcursor), vec![24, 48]);
    assert_eq!(first_image_spot(&xcursor), [12, 12]);
    assert_eq!(
        fs::read_link(theme.join("cursors/default")).unwrap(),
        PathBuf::from("left_ptr")
    );
}

#[test]
fn drawing_named_for_an_alias_is_used() {
    let dir = scratch("alias");
    let ready = ready_folder(&dir, &[centre_square]);
    let drawings = drawings_folder(&dir, &[("default.svg", CENTRE_SQUARE_SVG)]);
    let theme = built(&dir, &request(Some(drawings), ReadyMade::Xcursors(ready)));

    assert!(packed_files_hold(&theme, "left_ptr", "frame-1.svg"));
}

#[test]
fn different_drawing_falls_back_to_the_ready_made_bitmaps() {
    let dir = scratch("different");
    let ready = ready_folder(&dir, &[centre_square]);
    let drawings = drawings_folder(&dir, &[("left_ptr.svg", CORNER_SQUARE_SVG)]);
    let theme = built(&dir, &request(Some(drawings), ReadyMade::Xcursors(ready)));

    assert!(packed_files_hold(&theme, "left_ptr", "16-1.png"));
    assert!(!packed_files_hold(&theme, "left_ptr", "frame-1.svg"));
}

#[test]
fn single_drawing_for_an_animated_pointer_falls_back_to_bitmaps() {
    let dir = scratch("frame-count");
    let ready = ready_folder(&dir, &[centre_square, left_half]);
    let drawings = drawings_folder(&dir, &[("left_ptr.svg", CENTRE_SQUARE_SVG)]);
    let theme = built(&dir, &request(Some(drawings), ReadyMade::Xcursors(ready)));

    assert!(packed_files_hold(&theme, "left_ptr", "16-2.png"));
}

#[test]
fn numbered_frames_in_a_subfolder_draw_an_animated_pointer() {
    let dir = scratch("frames");
    let ready = ready_folder(&dir, &[centre_square, left_half]);
    let drawings = drawings_folder(
        &dir,
        &[
            ("left_ptr.svg", LEFT_HALF_SVG),
            ("left_ptr/left_ptr-02.svg", LEFT_HALF_SVG),
            ("left_ptr/left_ptr-01.svg", CENTRE_SQUARE_SVG),
        ],
    );
    let theme = built(&dir, &request(Some(drawings), ReadyMade::Xcursors(ready)));

    assert!(packed_files_hold(&theme, "left_ptr", "frame-2.svg"));
    let xcursor = fs::read(theme.join("cursors/left_ptr")).unwrap();
    assert_eq!(nominal_sizes(&xcursor), vec![24, 24, 48, 48]);
}

#[test]
fn listed_shapes_are_drawn_with_their_spot_and_aliases() {
    let dir = scratch("listed");
    let drawings = drawings_folder(&dir, &[("left_ptr.svg", CENTRE_SQUARE_SVG)]);
    let shapes = dir.join("shapes.toml");
    fs::write(
        &shapes,
        "[left_ptr]\nspot = [0.25, 0.5]\nframes = 1\naliases = [\"arrow\"]\n",
    )
    .unwrap();
    let theme = built(&dir, &request(Some(drawings), ReadyMade::Shapes(shapes)));

    let xcursor = fs::read(theme.join("cursors/left_ptr")).unwrap();
    assert_eq!(first_image_spot(&xcursor), [6, 12]);
    assert!(theme.join("cursors/arrow").is_symlink());
    assert!(packed_files_hold(&theme, "left_ptr", "frame-1.svg"));
}

#[test]
fn listed_shape_without_a_drawing_is_an_error() {
    let dir = scratch("listed-missing");
    let drawings = drawings_folder(&dir, &[]);
    let shapes = dir.join("shapes.toml");
    fs::write(&shapes, "[left_ptr]\nspot = [0.25, 0.5]\nframes = 1\n").unwrap();
    let into = dir.join("icons").join("mars-pointer-test");

    let result = build(&request(Some(drawings), ReadyMade::Shapes(shapes)), &into);

    assert!(matches!(result, Err(BuildError::NoDrawing { .. })));
    assert!(!into.exists());
}

#[test]
fn rebuilding_replaces_the_old_theme_and_leaves_no_work_behind() {
    let dir = scratch("rebuild");
    let ready = ready_folder(&dir, &[centre_square]);
    let wanted = request(None, ReadyMade::Xcursors(ready));
    let theme = built(&dir, &wanted);
    fs::write(theme.join("stale"), "").unwrap();

    built(&dir, &wanted);

    assert!(!theme.join("stale").exists());
    assert!(theme.join("cursors/left_ptr").exists());
    let leftovers: Vec<_> = fs::read_dir(theme.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(leftovers, vec!["mars-pointer-test"]);
}

#[test]
fn drawn_size_reads_the_size_the_xcursors_were_last_drawn_at() {
    let dir = scratch("drawn-size");
    let ready = ready_folder(&dir, &[centre_square]);
    let first = request(None, ReadyMade::Xcursors(ready));
    let theme = built(&dir, &first);
    assert_eq!(drawn_size(&theme), Some(24));

    let bigger = BuildRequest { size: 64, ..first };
    built(&dir, &bigger);
    assert_eq!(drawn_size(&theme), Some(64));
    assert_eq!(drawn_size(&dir.join("missing")), None);
}

#[test]
fn a_hotspot_marker_layer_is_left_out_of_the_drawing() {
    let marked = r##"<svg><g id="cursor"><path d="M1 1"/></g><g id="hotspot" clip-path="url(#c)"><g><rect fill="#FF3DFF"/></g><rect/></g><defs/></svg>"##;
    assert_eq!(
        without_hotspot_marker(marked),
        r#"<svg><g id="cursor"><path d="M1 1"/></g><defs/></svg>"#
    );
    let lone = r##"<svg><rect id="hotspot" fill="#FF3DFF"/><path/></svg>"##;
    assert_eq!(without_hotspot_marker(lone), "<svg><path/></svg>");
    let plain = r#"<svg><path d="M1 1"/></svg>"#;
    assert!(matches!(
        without_hotspot_marker(plain),
        std::borrow::Cow::Borrowed(_)
    ));
}

#[test]
fn two_builds_of_one_name_never_share_a_workbench() {
    let dir = scratch("workbenches");
    let into = dir.join("mars-pointer-test");
    let first = Workbench::beside(&into).unwrap();
    let second = Workbench::beside(&into).unwrap();
    assert_ne!(first.folder(), second.folder());
    fs::write(second.theme().join("index.theme"), "").unwrap();

    drop(first);
    second.swap_into(&into).unwrap();

    assert!(into.join("index.theme").exists());
    let leftovers: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(leftovers, vec!["mars-pointer-test"]);
}
