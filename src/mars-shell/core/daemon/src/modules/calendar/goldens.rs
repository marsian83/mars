use std::collections::BTreeMap;
use std::collections::HashMap;
use std::fmt::Write;
use std::path::Path;
use std::path::PathBuf;

use jiff::Zoned;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde_json::Value;
use serde_json::json;

use super::calendars;
use super::calendars::Calendar;
use super::events;
use super::events::CachedCalendar;
use super::events::Event;
use super::view;

use crate::util::xdg;

const GOLDENS: &str = include_str!("../../../../goldens/calendar.jsonl");
const VIEW_CALENDARS: [&str; 4] = ["basic", "people", "exceptions", "repeats"];
const VIEW_TODAY: &str = "2026-11-16";

type GatheredByZone = HashMap<String, BTreeMap<Date, Vec<Event>>>;

fn python_isoformat(moment: &Zoned) -> String {
    let seconds = moment.offset().seconds();
    let (sign, magnitude) = if seconds < 0 {
        ('-', -seconds)
    } else {
        ('+', seconds)
    };
    let mut offset = format!("{sign}{:02}:{:02}", magnitude / 3600, magnitude % 3600 / 60);
    if magnitude % 60 != 0 {
        write!(offset, ":{:02}", magnitude % 60).unwrap();
    }
    format!(
        "{}T{}{offset}",
        moment.date(),
        moment.time().strftime("%H:%M:%S")
    )
}

fn row(event: &Event) -> Value {
    json!([
        python_isoformat(&event.start),
        event.start.timestamp().as_second() as f64,
        python_isoformat(&event.end),
        event.end.timestamp().as_second() as f64,
        event.all_day,
        event.title,
        event.color,
        event.link,
        event.key()
    ])
}

fn ics_name(file: &str) -> String {
    match file.strip_suffix(".ics") {
        Some(_) => file.to_string(),
        None => format!("{file}.ics"),
    }
}

fn check_gather(case: &Value, dir: &Path) -> usize {
    let tz = TimeZone::get(case["tz"].as_str().unwrap()).unwrap();
    let today: Date = case["today"].as_str().unwrap().parse().unwrap();
    let cached: Vec<CachedCalendar> = case["files"]
        .as_array()
        .unwrap()
        .iter()
        .zip(case["colors"].as_array().unwrap())
        .map(|(file, color)| CachedCalendar {
            text: std::fs::read_to_string(dir.join(ics_name(file.as_str().unwrap()))).ok(),
            color: color.as_str().unwrap().to_string(),
        })
        .collect();
    let days = events::gather(&cached, today, &tz);
    let want = case["days"].as_object().unwrap();
    let got_days: Vec<String> = days.keys().map(ToString::to_string).collect();
    let want_days: Vec<String> = want.keys().cloned().collect();
    let missing = absent_from(&want_days, &got_days);
    let extra = absent_from(&got_days, &want_days);
    let titles = |day: &String| -> Vec<String> {
        days.iter()
            .filter(|(key, _)| &key.to_string() == day)
            .flat_map(|(_, events)| events.iter().map(|event| event.title.clone()))
            .collect()
    };
    assert!(
        missing.is_empty() && extra.is_empty(),
        "{} {}: days missing {missing:?}, extra {extra:?} ({:?})",
        case["tz"],
        case["today"],
        extra.iter().map(|day| titles(day)).collect::<Vec<_>>()
    );
    let mut entries = 0;
    for (day, events) in &days {
        let got: Vec<Value> = events.iter().map(row).collect();
        assert_eq!(
            Value::Array(got),
            want[&day.to_string()],
            "{} {} on {day}",
            case["tz"],
            case["today"]
        );
        entries += events.len();
    }
    entries
}

fn absent_from<'days>(days: &'days [String], others: &[String]) -> Vec<&'days String> {
    days.iter().filter(|day| !others.contains(day)).collect()
}

#[test]
fn made_up_calendars_against_their_python() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/calendar");
    let (mut cases, mut entries, mut views) = (0, 0, 0);
    let mut gathered = GatheredByZone::new();
    for line in GOLDENS.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        match case["case"].as_str().unwrap() {
            "gather" => {
                entries += check_gather(&case, &dir);
                cases += 1;
            }
            "config" => {
                let got: Vec<Value> = calendars::configured(case["text"].as_str().unwrap())
                    .into_iter()
                    .map(|calendar| {
                        json!([
                            calendar.url,
                            calendar.color,
                            calendar.name,
                            calendar.place()
                        ])
                    })
                    .collect();
                assert_eq!(Value::Array(got), case["out"], "{}", case["text"]);
            }
            "where" => {
                let calendar = Calendar {
                    url: case["url"].as_str().unwrap().into(),
                    color: "accent".into(),
                    name: String::new(),
                };
                assert_eq!(
                    calendar.place(),
                    case["out"].as_str().unwrap(),
                    "{}",
                    case["url"]
                );
                assert_eq!(
                    calendars::cache_name(&calendar.url),
                    case["cache"].as_str().unwrap()
                );
            }
            "sub" | "next" | "countdown" | "hero" | "day_title" => {
                check_view(&case, &dir, &mut gathered);
                views += 1;
            }
            other => panic!("{other}"),
        }
    }
    assert!(
        cases >= 6 && entries > 500 && views > 900,
        "{cases} {entries} {views}"
    );
}

fn zoned(seconds: f64, tz: &TimeZone) -> Zoned {
    view::instant_of_seconds(seconds)
        .unwrap()
        .to_zoned(tz.clone())
}

fn view_days<'gathered>(
    gathered: &'gathered mut GatheredByZone,
    dir: &Path,
    tz_name: &str,
    tz: &TimeZone,
) -> &'gathered BTreeMap<Date, Vec<Event>> {
    gathered.entry(tz_name.to_string()).or_insert_with(|| {
        let cached: Vec<CachedCalendar> = VIEW_CALENDARS
            .iter()
            .map(|name| CachedCalendar {
                text: std::fs::read_to_string(dir.join(format!("{name}.ics"))).ok(),
                color: "accent".to_string(),
            })
            .collect();
        events::gather(&cached, VIEW_TODAY.parse().unwrap(), tz)
    })
}

fn date_at(case: &Value, field: &str) -> Date {
    case[field].as_str().unwrap().parse().unwrap()
}

fn check_view(case: &Value, dir: &Path, gathered: &mut GatheredByZone) {
    let tz_name = case["tz"].as_str().unwrap_or("UTC");
    let tz = TimeZone::get(tz_name).unwrap();
    let days = view_days(gathered, dir, tz_name, &tz);
    match case["case"].as_str().unwrap() {
        "sub" => {
            let day = date_at(case, "day");
            let now = zoned(case["now"].as_f64().unwrap(), &tz);
            let event = days[&day]
                .iter()
                .find(|event| event.key() == case["key"].as_str().unwrap())
                .expect("the event");
            assert_eq!(
                json!({"text": view::sub(event, day, &now), "past": view::past(event, &now),
                       "join": view::join(event, &now).as_str()}),
                json!({"text": case["text"], "past": case["past"], "join": case["join"]}),
                "{case}"
            );
        }
        "next" => {
            let today = date_at(case, "today");
            let now = zoned(case["now"].as_f64().unwrap(), &tz);
            let on = |day: Date| days.get(&day).map_or(&[][..], Vec::as_slice);
            let got = view::next(on(today), on(today.tomorrow().unwrap()), today, &now)
                .map(|(event, text)| json!({"key": event.key(), "text": text}));
            assert_eq!(got.unwrap_or(Value::Null), case["out"], "{case}");
        }
        "countdown" => assert_eq!(
            view::countdown(case["secs"].as_f64().unwrap()),
            case["out"].as_str().unwrap(),
            "{case}"
        ),
        "hero" => {
            let hero = view::hero(date_at(case, "today"));
            assert_eq!(
                json!([hero.day, hero.weekday, hero.month_and_week]),
                case["out"],
                "{case}"
            );
        }
        "day_title" => {
            let got = view::day_title(date_at(case, "day"), date_at(case, "today"));
            assert_eq!(got, case["out"].as_str().unwrap(), "{case}");
        }
        other => panic!("{other}"),
    }
}

#[test]
fn real_calendars_against_their_python_where_present() {
    let dir = std::env::var_os("MARS_CALENDAR_REAL_GOLDENS").map_or_else(
        || xdg::home().join(".cache/mars/core-goldens/calendar"),
        PathBuf::from,
    );
    let Ok(text) = std::fs::read_to_string(dir.join("real.jsonl")) else {
        eprintln!("skipped: no {}", dir.join("real.jsonl").display());
        return;
    };
    let mut entries = 0;
    for line in text.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        entries += check_gather(&case, &dir);
    }
    eprintln!("real calendars: {entries} day entries equal");
}
