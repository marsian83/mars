#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

use std::env;
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::process::{self, Command, Output};

const PALETTE: &str = "000000,ffffff,ff0000,00ff00,0000ff";
const PIXELS: [[u8; 4]; 4] = [
    [255, 0, 0, 255],
    [0, 0, 255, 128],
    [255, 255, 255, 255],
    [0, 255, 0, 0],
];
const AVERAGED: [u8; 4] = [204, 102, 153, 160];
const ONE_STEP: u8 = 1;

fn scratch(name: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!("mars-recolour-{}-{name}", process::id()));
    fs::remove_dir_all(&dir).ok();
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_png(path: &Path) {
    let mut encoder = png::Encoder::new(BufWriter::new(File::create(path).unwrap()), 2, 2);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(PIXELS.as_flattened()).unwrap();
    writer.finish().unwrap();
}

fn read_png(path: &Path) -> Vec<u8> {
    let decoder = png::Decoder::new(std::io::BufReader::new(File::open(path).unwrap()));
    let mut reader = decoder.read_info().unwrap();
    let mut samples = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut samples).unwrap();
    samples.truncate(frame.buffer_size());
    samples
}

fn recolour(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mars-recolour"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn palette_colours_come_out_as_they_went_in_with_alpha_kept() {
    let dir = scratch("png");
    let input = dir.join("in.png");
    let output = dir.join("out.png");
    write_png(&input);
    let done = recolour(&[
        input.to_str().unwrap(),
        output.to_str().unwrap(),
        "--palette",
        PALETTE,
        "--strength",
        "0.85",
    ]);
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
    let samples = read_png(&output);
    for (got, wanted) in samples.chunks_exact(4).zip(PIXELS) {
        for (channel, (got, wanted)) in got.iter().zip(wanted).enumerate() {
            assert!(
                got.abs_diff(wanted) <= ONE_STEP,
                "channel {channel}: {got} vs {wanted}"
            );
        }
    }
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_jpeg_is_written_when_out_names_one() {
    let dir = scratch("jpeg");
    let input = dir.join("in.png");
    let output = dir.join("out.jpg");
    write_png(&input);
    let done = recolour(&[
        input.to_str().unwrap(),
        output.to_str().unwrap(),
        "--palette",
        "#2E3440,#88C0D0",
    ]);
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
    assert!(fs::read(&output).unwrap().starts_with(b"\xff\xd8\xff"));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_bad_palette_or_picture_fails_with_the_reason() {
    let dir = scratch("bad");
    let input = dir.join("in.png");
    fs::write(&input, b"<html>not found</html>").unwrap();
    let output = dir.join("out.jpg");
    let usage = recolour(&[
        input.to_str().unwrap(),
        output.to_str().unwrap(),
        "--palette",
        "zz",
    ]);
    assert_eq!(usage.status.code(), Some(2));
    let wrong = recolour(&[
        input.to_str().unwrap(),
        output.to_str().unwrap(),
        "--palette",
        PALETTE,
    ]);
    assert_eq!(wrong.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&wrong.stderr).contains("not a PNG or JPEG"));
    assert!(!output.exists());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn cover_alone_shrinks_without_recolouring() {
    let dir = scratch("cover");
    let input = dir.join("in.png");
    let output = dir.join("out.png");
    write_png(&input);
    let done = recolour(&[
        input.to_str().unwrap(),
        output.to_str().unwrap(),
        "--cover",
        "1x1",
    ]);
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
    assert_eq!(read_png(&output), AVERAGED);
    let nothing = recolour(&[input.to_str().unwrap(), output.to_str().unwrap()]);
    assert_eq!(nothing.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&nothing.stderr).contains("[--cover WIDTHxHEIGHT]"));
    fs::remove_dir_all(&dir).unwrap();
}
