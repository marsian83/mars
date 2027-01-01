use std::collections::VecDeque;
use std::env;
use std::fs;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::Mutex;

use serde_json::{Map, Value, json};

use super::lyrics::{self, Line, Lyrics, TimedLine, Timing, Word};
use super::players::{self, Arrival, Can, Files, Player, Players, Reading, Status};
use super::sponsor::{Cut, to_song, to_video};
use super::text::{self, Names, ShownNames, SongQuery, TitleParts};
use mars_fetch::http::{Http, HttpErr, Offline, Replay};

const GOLDENS: &str = include_str!("../../../../goldens/media.jsonl");

fn cases() -> impl Iterator<Item = Value> {
    GOLDENS
        .lines()
        .map(|l| serde_json::from_str(l).expect("a golden line"))
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn names(info: &Value) -> Names<'_> {
    Names {
        title: s(&info["title"]),
        artist: s(&info["artist"]),
        album: s(&info["album"]),
        url: s(&info["url"]),
    }
}

fn cuts(v: &Value) -> Vec<Cut> {
    v.as_array()
        .map(|a| {
            a.iter()
                .map(|c| Cut {
                    start: c[0].as_f64().unwrap(),
                    end: c[1].as_f64().unwrap(),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn timed(v: &Value) -> Vec<TimedLine> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|l| {
            let words: Vec<Word> = l[1]
                .as_array()
                .unwrap()
                .iter()
                .map(|w| Word {
                    start: w[0].as_f64().unwrap(),
                    duration: w[1].as_f64().unwrap(),
                    text: s(&w[2]).to_string(),
                })
                .collect();
            TimedLine {
                start: l[0].as_f64().unwrap(),
                words,
            }
        })
        .collect()
}

fn lrc(v: &Value) -> Vec<Line> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|l| Line {
            at: l[0].as_f64().unwrap(),
            text: s(&l[1]).to_string(),
        })
        .collect()
}

fn timed_json(lines: &[TimedLine]) -> Value {
    Value::Array(
        lines
            .iter()
            .map(|line| {
                json!([
                    line.start,
                    line.words
                        .iter()
                        .map(|w| json!([w.start, w.duration, w.text]))
                        .collect::<Vec<_>>()
                ])
            })
            .collect(),
    )
}

fn words_timing(v: &Value) -> Timing {
    if v.as_bool().unwrap() {
        Timing::Words
    } else {
        Timing::LinesOnly
    }
}

#[test]
fn names_urls_and_streams() {
    let mut n = 0;
    for c in cases() {
        match s(&c["case"]) {
            "names" => {
                let i = names(&c["info"]);
                let ShownNames { title, subtitle } = text::display_names(&i);
                assert_eq!(json!([title, subtitle]), c["display"], "{c}");
                assert_eq!(text::bar_label(&i), c["bar"], "{c}");
                let SongQuery { artist, title } = text::lyrics_query(&i);
                assert_eq!(json!([artist, title]), c["query"], "{c}");
                assert_eq!(text::clean_title(i.title), c["clean"], "{c}");
                let TitleParts {
                    parts,
                    show_dropped,
                } = text::title_parts(i.title, i.artist);
                assert_eq!(json!([parts, show_dropped]), c["parts"], "{c}");
                assert_eq!(lyrics::song_name(i.title), c["song_name"], "{c}");
                assert_eq!(text::folded(i.title), c["folded"], "{c}");
            }
            "url" => {
                let url = s(&c["url"]);
                assert_eq!(text::youtube_id(url), c["id"], "{url}");
                assert_eq!(text::youtube_thumb(url), c["thumb"], "{url}");
                let mut meta = Map::new();
                meta.insert("xesam:url".into(), url.into());
                assert_eq!(players::track(&meta).title, c["file_title"], "{url}");
            }
            "stream" => {
                let (name, title) = (s(&c["name"]), s(&c["title"]));
                assert_eq!(text::same_source(name, title), c["same"], "{c}");
                let suffix = text::wrapping(name, title);
                assert_eq!(suffix, c["wrapping"], "{c}");
                assert_eq!(text::stream_title(name, &suffix), c["stream_title"], "{c}");
                assert_eq!(text::stream_title(name, ""), c["stream_title_plain"], "{c}");
            }
            "clip" => assert_eq!(text::clip(s(&c["text"]), 18), c["out"], "{c}"),
            _ => continue,
        }
        n += 1;
    }
    assert!(n > 100, "{n}");
}

fn set_index(case: &Value, key: &str) -> usize {
    usize::try_from(case[key].as_u64().unwrap()).unwrap()
}

fn lrc_of(sets: &Value, case: &Value) -> Vec<Line> {
    lrc(&sets["lrc"][set_index(case, "lrc")])
}

fn timed_of(sets: &Value, case: &Value) -> Vec<TimedLine> {
    timed(&sets["timed"][set_index(case, "timed")])
}

fn check_lrc(c: &Value) {
    let got: Vec<Value> = lyrics::parse_lrc(s(&c["text"]))
        .into_iter()
        .map(|l| json!([l.at, l.text]))
        .collect();
    assert_eq!(Value::Array(got), c["out"], "{}", c["text"]);
}

fn check_yrc(c: &Value) {
    let t = lyrics::parse_yrc(s(&c["text"]));
    assert_eq!(timed_json(&t), c["out"], "{}", c["text"]);
    let even: Vec<bool> = t.iter().map(|l| lyrics::spread_evenly(&l.words)).collect();
    assert_eq!(json!(even), c["even"]);
    assert_eq!(json!(lyrics::sung(&t)), c["sung"]);
}

fn check_tidy(c: &Value) {
    let lines: Vec<&str> = c["lines"].as_array().unwrap().iter().map(s).collect();
    let tidied: Vec<String> = lines.iter().map(|l| lyrics::tidy(l)).collect();
    assert_eq!(json!(tidied), c["out"]);
    let credits: Vec<bool> = lines.iter().map(|l| lyrics::credit(l)).collect();
    assert_eq!(json!(credits), c["credit"]);
}

fn check_credit(c: &Value) {
    let t = s(&c["text"]);
    assert_eq!(
        (lyrics::credit(t), lyrics::tidy(t), lyrics::squash(t)),
        (
            c["out"].as_bool().unwrap(),
            s(&c["tidy"]).to_string(),
            s(&c["squash"]).to_string()
        ),
        "{t}"
    );
}

fn check_vocabulary(c: &Value) {
    let mut words: Vec<String> = lyrics::vocabulary([s(&c["text"])]).into_iter().collect();
    words.sort();
    assert_eq!(json!(words), c["out"], "{}", c["text"]);
}

fn check_pair(sets: &Value, c: &Value) {
    let (l, t, k) = (lrc_of(sets, c), timed_of(sets, c), cuts(&c["cuts"]));
    assert_eq!(
        lyrics::lines_agree(&l, &t, &k),
        c["agree"],
        "pair {} {} {k:?}",
        c["lrc"],
        c["timed"]
    );
    assert_eq!(
        lyrics::another_version(&l, &t),
        c["another"],
        "pair {} {}",
        c["lrc"],
        c["timed"]
    );
}

fn check_rows(sets: &Value, c: &Value) {
    let (l, t) = (lrc_of(sets, c), timed_of(sets, c));
    assert_eq!(
        lyrics::word_rows(&t, 200.5, &l, words_timing(&c["words_timed"])),
        c["out"],
        "rows {} {}",
        c["lrc"],
        c["timed"]
    );
}

fn check_timed_to_video(sets: &Value, c: &Value) {
    let synced = &sets["lrc"][set_index(c, "lrc")];
    let found = json!({"synced": synced, "duration": c["duration"]});
    assert_eq!(
        lyrics::timed_to_video(&found, c["length"].as_f64().unwrap(), &cuts(&c["cuts"])),
        c["out"],
        "{c}"
    );
}

fn check_clock(c: &Value) {
    let (t, k) = (c["t"].as_f64().unwrap(), cuts(&c["cuts"]));
    assert_eq!(
        (to_song(t, &k), to_video(t, &k)),
        (c["song"].as_f64().unwrap(), c["video"].as_f64().unwrap()),
        "{c}"
    );
}

#[test]
fn lyrics_lines() {
    let mut sets = Value::Null;
    let mut n = 0;
    for c in cases() {
        match s(&c["case"]) {
            "lrc" => check_lrc(&c),
            "yrc" => check_yrc(&c),
            "tidy" => check_tidy(&c),
            "credit" => check_credit(&c),
            "vocabulary" => check_vocabulary(&c),
            "sets" => sets = c.clone(),
            "pair" => check_pair(&sets, &c),
            "rows" => check_rows(&sets, &c),
            "timed_to_video" => check_timed_to_video(&sets, &c),
            "clock" => check_clock(&c),
            _ => continue,
        }
        n += 1;
    }
    assert!(n > 200, "{n}");
}

struct Logged<H: Http> {
    http: H,
    asked: Mutex<Vec<String>>,
}

impl<H: Http> Logged<H> {
    fn new(http: H) -> Logged<H> {
        Logged {
            http,
            asked: Mutex::new(Vec::new()),
        }
    }

    fn asked(&self) -> Value {
        json!(*self.asked.lock().unwrap())
    }
}

impl<H: Http> Http for Logged<H> {
    fn get(&self, url: &str) -> Result<Vec<u8>, HttpErr> {
        self.asked.lock().unwrap().push(url.to_string());
        self.http.get(url)
    }

    fn get_with_secret_header(&self, url: &str, header: &str) -> Result<Vec<u8>, HttpErr> {
        self.asked.lock().unwrap().push(url.to_string());
        self.http.get_with_secret_header(url, header)
    }
}

fn cache_files(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for sub in ["lyrics", "nonmusic"] {
        if let Ok(rd) = fs::read_dir(dir.join(sub)) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if Path::new(&name).extension().is_some_and(|e| e == "json") {
                    out.push(format!("{sub}/{name}"));
                }
            }
        }
    }
    out.sort();
    out
}

struct Scratch {
    dir: PathBuf,
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(e) = fs::remove_dir_all(&self.dir) {
            log::debug!("removing {}: {e}", self.dir.display());
        }
    }
}

fn scratch(tag: &str) -> Scratch {
    let dir = env::temp_dir().join(format!("mars-core-media-{tag}-{}", process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::create_dir_all(&dir).unwrap();
    Scratch { dir }
}

fn rows(found: Option<Lyrics>) -> Value {
    found.map_or(Value::Null, |lyrics| lyrics.rows)
}

#[test]
fn lookups_replayed() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../daemon/tests/fixtures/http");
    let dir = scratch("fetch");
    let mut n = 0;
    for c in cases() {
        let kind = s(&c["case"]);
        if kind != "fetch" && kind != "offline" {
            continue;
        }
        let cache = dir.dir.join(format!("c{n}"));
        let info = &c["info"];
        let t = lyrics::Track {
            names: names(info),
            length: info["length"].as_f64().unwrap(),
        };
        let now = c["now"].as_f64().unwrap_or(1_794_600_000.0);
        if kind == "offline" {
            let found = lyrics::find_lyrics(&Offline, &cache, &t, now);
            assert_eq!(rows(found.lyrics), c["lyrics"], "{info}");
            assert_eq!(found.cuts, cuts(&c["cuts"]), "{info}");
            assert_eq!(json!(cache_files(&cache)), c["files"]);
        } else {
            let http = Logged::new(Replay(fixtures.clone()));
            let found = lyrics::find_lyrics(&http, &cache, &t, now);
            assert_eq!(rows(found.lyrics), c["lyrics"], "{info}");
            assert_eq!(found.cuts, cuts(&c["cuts"]), "{info}");
            assert_eq!(http.asked(), c["requests"], "{info}");
            assert_eq!(json!(cache_files(&cache)), c["files"], "{info}");
            http.asked.lock().unwrap().clear();
            let again = lyrics::find_lyrics(&http, &cache, &t, now);
            assert_eq!(rows(again.lyrics), c["again"], "{info}");
            assert_eq!(http.asked(), c["again_requests"], "{info}");
            assert_eq!(
                lyrics::lyrics_key(t.names.title, t.names.url, t.length),
                c["key"]
            );
        }
        n += 1;
    }
    assert_eq!(n, 23);
}

#[test]
fn lrclib_choices() {
    let dir = scratch("synthetic");
    let mut n = 0;
    for c in cases().filter(|c| c["case"] == "synthetic_fetch") {
        let replay = dir.dir.join(format!("replay{n}"));
        fs::create_dir_all(&replay).unwrap();
        fs::write(
            replay.join(mars_fetch::http::url_file(s(&c["answer"]["url"]))),
            c["answer"].to_string(),
        )
        .unwrap();
        let info = &c["info"];
        let t = lyrics::Track {
            names: names(info),
            length: info["length"].as_f64().unwrap(),
        };
        let http = Logged::new(Replay(replay));
        let found = lyrics::find_lyrics(
            &http,
            &dir.dir.join(format!("cache{n}")),
            &t,
            c["now"].as_f64().unwrap(),
        );
        assert_eq!(rows(found.lyrics), c["lyrics"], "{info}");
        assert_eq!(http.asked(), c["requests"], "{info}");
        n += 1;
    }
    assert_eq!(n, 2);
}

#[test]
fn sponsorblock_sections() {
    let dir = scratch("sponsor");
    let mut n = 0;
    for c in cases().filter(|c| c["case"] == "sponsor") {
        let replay = dir.dir.join(format!("replay{n}"));
        fs::create_dir_all(&replay).unwrap();
        let url = s(&c["answer"]["url"]);
        fs::write(
            replay.join(mars_fetch::http::url_file(url)),
            c["answer"].to_string(),
        )
        .unwrap();
        let cache = dir.dir.join(format!("cache{n}"));
        let got = super::sponsor::non_music(
            &Replay(replay),
            &cache,
            s(&c["url"]),
            c["now"].as_f64().unwrap(),
        );
        assert_eq!(got, cuts(&c["out"]), "{c}");
        let mut cached: Vec<String> = fs::read_dir(cache.join("nonmusic"))
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        cached.sort();
        assert_eq!(json!(cached), c["cached"], "{c}");
        n += 1;
    }
    assert_eq!(n, 6);
}

fn player(v: &Value) -> Player {
    Player {
        instance: s(&v["instance"]).to_string(),
        status: Status::from(s(&v["status"])),
        meta: v["meta"].as_object().cloned().unwrap_or_default(),
        can: Can::default(),
    }
}

fn file_view(f: &Files) -> Value {
    let read = |p: &Path| fs::read_to_string(p).ok();
    json!({
        "choice": read(&f.choice),
        "known": read(&f.known).map(|t| serde_json::from_str::<Value>(&t).unwrap()),
        "clock": read(&f.clock).map(|t| serde_json::from_str::<Value>(&t).unwrap()),
    })
}

fn view(p: &mut Players, pos: Option<f64>) -> Value {
    let cur = p.current();
    let track = cur
        .as_ref()
        .and_then(|c| p.track(&c.instance))
        .map(|t| t.json());
    json!({
        "current": cur.map(|c| c.instance),
        "shown": p.shown().iter().map(|x| x.instance.clone()).collect::<Vec<_>>(),
        "order": p.all().iter().map(|x| x.instance.clone()).collect::<Vec<_>>(),
        "chosen": p.chosen,
        "track": track,
        "pos": pos,
        "files": file_view(&p.files),
    })
}

fn settle(p: &mut Players, asks: &mut VecDeque<Value>, now: f64) {
    let touched = p.take_resample();
    for i in &touched {
        let answer = asks.pop_front().expect("an ask recorded");
        p.position(i, Reading::Asked(answer.as_f64()), now);
    }
    if !touched.is_empty() {
        p.save_clock();
    }
}

struct Moment {
    wall: f64,
    mono: f64,
}

fn start_players(dir: &Path, c: &Value, at: &Moment) -> Players {
    let run = dir.join(format!("run{}", c["run"].to_string().trim_matches('"')));
    fs::create_dir_all(&run).unwrap();
    let files = Files::in_dir(&run);
    if let Some(choice) = c["choice"].as_str() {
        fs::write(&files.choice, choice).unwrap();
    }
    let mut p = Players::new(files);
    let found = c["players"]
        .as_array()
        .unwrap()
        .iter()
        .map(player)
        .collect();
    p.start(found, at.mono);
    p
}

fn tick(p: &mut Players, asks: &mut VecDeque<Value>, wall: f64) -> Option<f64> {
    let current = p.current()?;
    let reading = if p.would_ask(&current.instance, wall) {
        Reading::Asked(asks.pop_front().expect("an ask").as_f64())
    } else {
        Reading::Estimate
    };
    p.position(&current.instance, reading, wall)
}

fn apply_event(
    p: &mut Players,
    ev: &Value,
    asks: &mut VecDeque<Value>,
    at: &Moment,
) -> Option<f64> {
    let i = s(&ev["instance"]);
    match s(&ev["e"]) {
        "appear" => p.manage(player(ev), Arrival::WhileRunning, at.mono),
        "vanish" => p.vanished(i),
        "status" => p.status(i, Status::from(s(&ev["status"])), at.mono),
        "metadata" => p.metadata(i, ev["meta"].as_object().cloned().unwrap_or_default()),
        "seeked" => p.on_seeked(i, ev["us"].as_i64().unwrap(), at.wall),
        "choice" => {
            fs::write(&p.files.choice, i).unwrap();
            p.choice_file();
        }
        "tick" => return tick(p, asks, at.wall),
        _ => {}
    }
    None
}

struct OwnCount {
    steps: RangeInclusive<usize>,
    player: &'static str,
    position: f64,
    lost: bool,
}

const SEEKED_NEAR_ZERO_IS_BELIEVED: [OwnCount; 3] = [
    OwnCount {
        steps: 241..=242,
        player: "chromium.instance9",
        position: 0.0,
        lost: false,
    },
    OwnCount {
        steps: 296..=301,
        player: "vlc",
        position: 0.0,
        lost: false,
    },
    OwnCount {
        steps: 364..=364,
        player: "firefox.instance_1_2",
        position: 0.0,
        lost: false,
    },
];
const STUCK_PLAYER_KEEPS_ITS_COUNT_WHEN_IT_STOPS: [OwnCount; 2] = [
    OwnCount {
        steps: 69..=70,
        player: "spotify",
        position: 4.2,
        lost: true,
    },
    OwnCount {
        steps: 454..=458,
        player: "mpv",
        position: 403.1,
        lost: true,
    },
];
const SHOWN_AFTER_A_STUCK_PLAYER_STOPS: (usize, f64) = (458, 403.1);
const SHOWN_WITHOUT_THE_PAUSE: (usize, f64) = (489, 400.0);

fn check_own_counts(shown: &mut Value, recorded: &mut Value, n: usize) {
    let Some(clocks) = shown["files"]["clock"].as_object_mut() else {
        return;
    };
    let recorded = &mut recorded["files"]["clock"];
    for (player, clock) in clocks.iter_mut() {
        let heard_at = clock["rep_at"].take().as_f64();
        let recorded_at = recorded[player]["rep_at"].take().as_f64();
        assert!(heard_at >= recorded_at, "step {n}: {player}");
    }
    for own in SEEKED_NEAR_ZERO_IS_BELIEVED
        .iter()
        .chain(&STUCK_PLAYER_KEEPS_ITS_COUNT_WHEN_IT_STOPS)
        .filter(|own| own.steps.contains(&n))
    {
        let clock = &mut clocks[own.player];
        let counted = clock["pos"].take().as_f64().unwrap();
        assert!((counted - own.position).abs() < 1e-3, "step {n}: {counted}");
        assert_eq!(clock["lost"].take(), own.lost, "step {n}");
        clock["ask_at"].take();
        for field in ["pos", "lost", "ask_at"] {
            recorded[own.player][field].take();
        }
    }
}

#[test]
fn players_against_their_python() {
    let dir = scratch("players");
    let mut players: Option<Players> = None;
    let mut n = 0;
    for c in cases() {
        let kind = s(&c["case"]);
        if kind != "players_start" && kind != "players_event" {
            continue;
        }
        let at = Moment {
            wall: c["now"]["wall"].as_f64().unwrap(),
            mono: c["now"]["mono"].as_f64().unwrap(),
        };
        let mut asks: VecDeque<Value> = c["asks"].as_array().cloned().unwrap_or_default().into();
        let mut pos = None;
        if kind == "players_start" {
            players = Some(start_players(&dir.dir, &c, &at));
        } else {
            pos = apply_event(players.as_mut().unwrap(), &c["ev"], &mut asks, &at);
        }
        let p = players.as_mut().unwrap();
        settle(p, &mut asks, at.wall);
        assert!(asks.is_empty(), "asks left over: {c}");
        let mut shown = view(p, pos);
        let mut recorded = c["out"].clone();
        for (step, position) in [SHOWN_AFTER_A_STUCK_PLAYER_STOPS, SHOWN_WITHOUT_THE_PAUSE] {
            if step == n {
                let counted = shown["pos"].take().as_f64().unwrap();
                assert!((counted - position).abs() < 1e-3, "step {n}: {counted}");
                recorded["pos"].take();
            }
        }
        check_own_counts(&mut shown, &mut recorded, n);
        assert_eq!(shown, recorded, "step {n}: {c}");
        n += 1;
    }
    assert!(n > 300, "{n}");
}
