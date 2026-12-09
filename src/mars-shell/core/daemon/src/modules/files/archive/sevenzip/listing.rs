use std::ffi::OsStr;
use std::path::Path;

use serde_json::{Value, json};

use super::super::child::Refusal;
use super::running::run;
use crate::util::wire_path::wire_path;

const MS_PER_DAY: i64 = 86_400_000;

pub(in super::super) fn listed(archive: &Path, password: &str) -> Result<Vec<Value>, Refusal> {
    let output = run(
        &[
            OsStr::new("l"),
            OsStr::new("-slt"),
            OsStr::new("-ba"),
            OsStr::new("-sccUTF-8"),
            OsStr::new("--"),
            archive.as_os_str(),
        ],
        password,
    )?;
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(text.split("\n\n").filter_map(entry_of).collect())
}

pub(super) fn entry_of(block: &str) -> Option<Value> {
    let field = |key: &str| {
        block.lines().find_map(|line| {
            let value = line.strip_prefix(key)?.strip_prefix(" =")?;
            Some(value.strip_prefix(' ').unwrap_or(value))
        })
    };
    let name = field("Path").filter(|name| !name.is_empty())?;
    let attributes = field("Attributes").unwrap_or_default();
    let mode = attributes.split_whitespace().nth(1).unwrap_or_default();
    let kind = if mode.starts_with('l') {
        "link"
    } else if mode.starts_with('d') || attributes.starts_with('D') {
        "folder"
    } else {
        "file"
    };
    let size = field("Size").and_then(|size| size.parse::<u64>().ok());
    let modified_ms = field("Modified").and_then(utc_ms).unwrap_or(0);
    let encrypted = field("Encrypted") == Some("+");
    Some(json!([
        wire_path(Path::new(name)),
        kind,
        size,
        modified_ms,
        encrypted
    ]))
}

pub(super) fn utc_ms(text: &str) -> Option<i64> {
    let (date, time) = text.split_once(' ')?;
    let mut ymd = date.split('-').map(str::parse::<i64>);
    let (year, month, day) = (ymd.next()?.ok()?, ymd.next()?.ok()?, ymd.next()?.ok()?);
    let (clock, fraction) = time.split_once('.').unwrap_or((time, "0"));
    let mut hms = clock.split(':').map(str::parse::<i64>);
    let (hour, minute, second) = (hms.next()?.ok()?, hms.next()?.ok()?, hms.next()?.ok()?);
    let millis = format!("{fraction:0<3}")[..3].parse::<i64>().ok()?;
    let seconds = hour * 3_600 + minute * 60 + second;
    Some(days_from_civil(year, month, day) * MS_PER_DAY + seconds * 1_000 + millis)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}
