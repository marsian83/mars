#![expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a measurement: it prints its results"
)]

use std::borrow::Cow;
use std::env;
use std::fs;
use std::hint;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use mars_core_bench::{Run, report, run_of};
use mars_core_proto::patch;
use mars_core_proto::{FromCore, Msg};
use serde_json::{Value, json};

const RUNS: usize = 5;
const PER_RUN: usize = 200;
const SYNTHETIC_CLIPBOARD_ROWS: usize = 1000;
const SYNTHETIC_PREVIEW_CHARS: usize = 400;
const LAUNCHER_ROWS: usize = 2000;

enum Sent {
    Snapshot,
    Patch,
}

struct Case {
    name: String,
    data: Value,
    sent: Sent,
}

fn main() -> anyhow::Result<()> {
    let out = PathBuf::from(env::args().nth(1).expect("usage: m1 OUTDIR"));
    fs::create_dir_all(&out)?;
    for case in cases()? {
        let msg = message_of(case.data, &case.name, &case.sent);
        let line = msg.to_line();
        fs::write(out.join(format!("{}.json", case.name)), &line)?;
        let (encode, decode) = encode_and_decode_runs(&msg)?;
        let (name, bytes) = (&case.name, line.len());
        eprintln!("{name}: {bytes} bytes");
        println!(
            "{}",
            report(&format!("{name} encode serde ({bytes} B)"), &encode)
        );
        println!(
            "{}",
            report(&format!("{name} decode serde ({bytes} B)"), &decode)
        );
    }
    Ok(())
}

fn message_of(mut data: Value, name: &str, sent: &Sent) -> Msg {
    match &mut data {
        Value::Array(rows) => {
            for row in rows {
                patch::normalize(row);
            }
        }
        other => patch::normalize(other),
    }
    match sent {
        Sent::Patch => FromCore::Set {
            topic: "audio".into(),
            seq: 812,
            data: Cow::Owned(data),
        },
        Sent::Snapshot => FromCore::Snap {
            topic: name.to_string().into(),
            seq: Some(1),
            ready: None,
            data: Cow::Owned(data),
            more: None,
        },
    }
}

fn encode_and_decode_runs(msg: &Msg) -> anyhow::Result<(Vec<Run>, Vec<Run>)> {
    let mut encode_runs = Vec::new();
    let mut decode_runs = Vec::new();
    for _ in 0..RUNS {
        let mut encode = Vec::with_capacity(PER_RUN);
        let mut decode = Vec::with_capacity(PER_RUN);
        for _ in 0..PER_RUN {
            let started = Instant::now();
            let line = hint::black_box(msg).to_line();
            encode.push(started.elapsed());
            let started = Instant::now();
            let decoded: Msg = serde_json::from_slice(hint::black_box(&line[..line.len() - 1]))?;
            decode.push(started.elapsed());
            hint::black_box(decoded);
        }
        encode_runs.push(run_of(encode));
        decode_runs.push(run_of(decode));
    }
    Ok((encode_runs, decode_runs))
}

fn cases() -> anyhow::Result<Vec<Case>> {
    let snapshot = |name: &str, rows: Vec<Value>| Case {
        name: name.to_string(),
        data: Value::Array(rows),
        sent: Sent::Snapshot,
    };
    let data_dir = mars_prefix::share().join("data");
    Ok(vec![
        snapshot("clipboard-real", clipboard_history()?),
        snapshot("clipboard-1000", synthetic_clipboard()),
        snapshot("launcher-2000", launcher_rows()),
        snapshot("emoji-table", emoji_rows(&data_dir)?),
        Case {
            name: "patch-small".into(),
            data: json!({"sink": {"volume": 0.5}}),
            sent: Sent::Patch,
        },
    ])
}

fn clipboard_history() -> anyhow::Result<Vec<Value>> {
    let list = Command::new("cliphist")
        .args(["-preview-width", "400", "list"])
        .output()?;
    Ok(String::from_utf8_lossy(&list.stdout)
        .lines()
        .filter_map(clipboard_row)
        .collect())
}

fn synthetic_clipboard() -> Vec<Value> {
    let alphabet: Vec<char> = ('a'..='z').collect();
    (0..SYNTHETIC_CLIPBOARD_ROWS)
        .map(|row| {
            let preview: String = (0..SYNTHETIC_PREVIEW_CHARS)
                .map(|column| alphabet[(row * 7 + column) % alphabet.len()])
                .collect();
            clipboard_row(&format!("{}\t{preview}", 100_000 + row)).expect("the line has a tab")
        })
        .collect()
}

fn launcher_rows() -> Vec<Value> {
    (0..LAUNCHER_ROWS)
        .map(|row| {
            json!({"id": format!("app:org.example.App{row}.desktop"), "title": format!("Example App {row}"),
                   "sub": "Opens documents and things", "caption": "Application", "alt_hint": null,
                   "prose": false, "note": false,
                   "lead": {"icons": [format!("org.example.App{row}"), "application-x-executable"], "running": row % 9 == 0}})
        })
        .collect()
}

fn emoji_rows(data_dir: &Path) -> anyhow::Result<Vec<Value>> {
    let mut rows = Vec::new();
    for line in fs::read_to_string(data_dir.join("emoji.tsv"))?.lines() {
        if let [id, group, _, name, keywords, ..] = line.split('\t').collect::<Vec<_>>()[..] {
            rows.push(
                json!({"id": id, "name": name, "group": group, "tones": false, "keywords": keywords}),
            );
        }
    }
    let kaomoji = fs::read_to_string(data_dir.join("kaomoji.tsv"))?;
    for line in kaomoji.lines().filter(|line| !line.starts_with('#')) {
        if let [id, group, name, ..] = line.split('\t').collect::<Vec<_>>()[..] {
            rows.push(
                json!({"id": id, "name": name, "group": group, "tones": false, "keywords": name}),
            );
        }
    }
    Ok(rows)
}

fn clipboard_row(line: &str) -> Option<Value> {
    let (id, preview) = line.split_once('\t')?;
    let kind = if preview.starts_with("[[ binary data") {
        "image"
    } else {
        "text"
    };
    Some(
        json!({"id": id, "kind": kind, "preview": preview, "haystack": preview.to_lowercase(),
                "thumb": null, "color": null, "folder": null}),
    )
}
