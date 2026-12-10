use std::cmp::Ordering;
use std::collections::HashMap;
use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use serde_json::Value;
use serde_json::json;

use crate::modules::launcher::act::Act;
use crate::modules::launcher::row::Row;
use crate::modules::launcher::text;
use crate::modules::launcher::text::Letters;
use crate::modules::launcher::text::Text;
use crate::modules::launcher::text::Typos;
use crate::util::age;
use crate::util::desktop::Entry;
use crate::util::steam::app_info;
use crate::util::steam::app_info::AppInfo;
use crate::util::steam::installed;

const LISTING_WORDS: [&str; 2] = ["game", "games"];
const LISTED: usize = 5;
const LIST_SCORE: f64 = 50.0;
const RECENT_MAX: f64 = 8.0;
const RECENT_DECAY: Duration = Duration::from_hours(7 * 24);
const GLYPH: &str = "\u{f11b}";
const STEAM: &str = "steam";
const RUN_GAME_URL: &str = "steam://rungameid/";
const WINDOW_CLASS_START: &str = "steam_app_";

struct Game {
    app_id: String,
    name: String,
    last_played: Option<f64>,
    icon: Option<String>,
    fields: Vec<(Text, f64)>,
}

impl Game {
    fn recency_bonus(&self, now: f64) -> f64 {
        self.last_played.map_or(0.0, |played| {
            let age = (now - played).max(0.0);
            RECENT_MAX * (-age / RECENT_DECAY.as_secs_f64()).exp()
        })
    }
}

fn shortcut_app(entry: &Entry) -> Option<&str> {
    let app_id = entry
        .exec
        .strip_prefix(STEAM)?
        .trim_start()
        .strip_prefix(RUN_GAME_URL)?;
    (!app_id.is_empty() && app_id.bytes().all(|byte| byte.is_ascii_digit())).then_some(app_id)
}

fn cached_icon(root: &Path, app_id: &str, info: Option<&AppInfo>) -> Option<String> {
    let name = &info?.icon;
    let file = root.join(format!("appcache/librarycache/{app_id}/{name}.jpg"));
    file.is_file().then(|| file.to_string_lossy().into_owned())
}

#[derive(Default)]
pub(in crate::modules::launcher) struct Library {
    newest_first: Vec<Game>,
    known_apps: HashSet<String>,
    window_by_app: HashMap<String, String>,
    pub claimed: HashSet<String>,
}

impl Library {
    #[must_use]
    pub(in crate::modules::launcher) fn load(
        root: &Path,
        entries: &[Entry],
        windows: &[Value],
    ) -> Library {
        let info_by_app = app_info::of_every_app(root);
        let shortcut_icons: HashMap<&str, &str> = entries
            .iter()
            .filter_map(|entry| Some((shortcut_app(entry)?, entry.icon.as_deref()?)))
            .collect();
        let manifests = installed::manifests(root);
        let mut known_apps: HashSet<String> = info_by_app.keys().cloned().collect();
        known_apps.extend(manifests.iter().map(|manifest| manifest.app_id.clone()));
        let mut newest_first: Vec<Game> = manifests
            .into_iter()
            .filter(|manifest| installed::is_launched(info_by_app.get(&manifest.app_id)))
            .map(|manifest| Game {
                icon: shortcut_icons
                    .get(manifest.app_id.as_str())
                    .map(|name| (*name).to_string())
                    .or_else(|| {
                        cached_icon(root, &manifest.app_id, info_by_app.get(&manifest.app_id))
                    }),
                fields: vec![(Text::new(&manifest.name), 1.0)],
                app_id: manifest.app_id,
                name: manifest.name,
                last_played: manifest.last_played,
            })
            .collect();
        newest_first.sort_by(|a, b| {
            b.last_played
                .partial_cmp(&a.last_played)
                .unwrap_or(Ordering::Equal)
        });
        let mut library = Library {
            newest_first,
            known_apps,
            window_by_app: HashMap::new(),
            claimed: HashSet::new(),
        };
        library.match_windows(windows);
        library
    }

    fn match_windows(&mut self, windows: &[Value]) {
        for window in windows {
            let field = |key: &str| window.get(key).and_then(Value::as_str).unwrap_or("");
            let class = text::lower(field("class"));
            let Some(app_id) = class.strip_prefix(WINDOW_CLASS_START) else {
                continue;
            };
            if self.window_by_app.contains_key(app_id)
                || !self.newest_first.iter().any(|game| game.app_id == app_id)
            {
                continue;
            }
            let address = field("address");
            self.window_by_app
                .insert(app_id.to_string(), address.to_string());
            self.claimed.insert(format!("window:{address}"));
        }
    }

    #[must_use]
    pub(in crate::modules::launcher) fn replaces(&self, entry: &Entry) -> bool {
        shortcut_app(entry).is_some_and(|app_id| self.known_apps.contains(app_id))
    }

    #[must_use]
    pub(in crate::modules::launcher) fn rows(&self, words: &[String], now: f64) -> Vec<Row> {
        if words.is_empty() {
            return vec![];
        }
        let terms: Vec<String> = words
            .iter()
            .filter(|word| !LISTING_WORDS.contains(&word.as_str()))
            .cloned()
            .collect();
        if terms.is_empty() {
            return self
                .newest_first
                .iter()
                .take(LISTED)
                .map(|game| self.row(game, LIST_SCORE + game.recency_bonus(now), now))
                .collect();
        }
        self.newest_first
            .iter()
            .filter_map(|game| {
                let score = text::best(&terms, &game.fields, Letters::MayScatter, Typos::Refused)?;
                Some(self.row(game, score + game.recency_bonus(now), now))
            })
            .collect()
    }

    fn row(&self, game: &Game, score: f64, now: f64) -> Row {
        let window = self.window_by_app.get(&game.app_id);
        let mut row = Row::new(
            game.name.clone(),
            if window.is_some() { "Running" } else { "Game" },
            score,
            format!("steam:{}", game.app_id),
        );
        row.running = window.is_some();
        row.icon.clone_from(&game.icon);
        row.glyph = GLYPH.into();
        row.act = Some(if let Some(address) = window {
            Act::focus_window(address)
        } else {
            let url = format!("{RUN_GAME_URL}{}", game.app_id);
            Act::command("spawn.cmd", json!({"argv": [STEAM, url], "app": true}))
        });
        if window.is_none()
            && let Some(played) = game.last_played
        {
            row.sub = format!("played {}", age::ago(now - played));
        }
        row
    }
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;
    use std::path::PathBuf;
    use std::process;

    use super::*;
    use mars_core_testkit::steam_app_info::encoded;

    const NOW: f64 = 1_800_000_000.0;
    const HOUR: f64 = 3600.0;
    const ICON_NAME: &str = "aa11";

    fn steam_root(name: &str) -> PathBuf {
        let root = env::temp_dir().join(format!("mars-core-steam-{}-{name}", process::id()));
        if root.exists() {
            fs::remove_dir_all(&root).unwrap();
        }
        fs::create_dir_all(root.join("steamapps")).unwrap();
        fs::create_dir_all(root.join("appcache")).unwrap();
        fs::write(
            root.join("steamapps/libraryfolders.vdf"),
            format!(
                "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n",
                root.display()
            ),
        )
        .unwrap();
        fs::write(
            root.join("appcache/appinfo.vdf"),
            encoded(&[
                (70, "Game", ICON_NAME),
                (80, "Game", ICON_NAME),
                (90, "Game", ICON_NAME),
                (1_493_710, "Tool", ICON_NAME),
            ]),
        )
        .unwrap();
        root
    }

    fn install(root: &Path, app_id: &str, name: &str, hours_since_played: Option<f64>) {
        let last_played = hours_since_played.map_or(0.0, |hours| NOW - hours * HOUR);
        fs::write(
            root.join(format!("steamapps/appmanifest_{app_id}.acf")),
            format!(
                "\"AppState\"\n{{\n\t\"appid\"\t\t\"{app_id}\"\n\t\"name\"\t\t\"{name}\"\n\t\"LastPlayed\"\t\t\"{last_played}\"\n}}\n"
            ),
        )
        .unwrap();
    }

    fn shortcut(app_id: &str, icon: &str) -> Entry {
        Entry {
            exec: format!("steam steam://rungameid/{app_id}"),
            icon: Some(icon.to_string()),
            ..Entry::default()
        }
    }

    fn rows(library: &Library, query: &str) -> Vec<Row> {
        let words: Vec<String> = query.split(' ').map(String::from).collect();
        library.rows(&words, NOW)
    }

    fn titles(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|row| row.title.as_str()).collect()
    }

    #[test]
    fn installed_games_are_rows_and_tools_are_not() {
        let root = steam_root("rows");
        install(&root, "70", "Half-Life", Some(3.0));
        install(&root, "1493710", "Proton Experimental", None);
        let library = Library::load(&root, &[], &[]);

        let found = rows(&library, "half");
        assert_eq!(titles(&found), ["Half-Life"]);
        assert_eq!(found[0].kind, "Game");
        assert_eq!(found[0].key, "steam:70");
        assert_eq!(found[0].sub, "played 3 h ago");
        assert_eq!(
            found[0].act,
            Some(Act::command(
                "spawn.cmd",
                json!({"argv": ["steam", "steam://rungameid/70"], "app": true})
            ))
        );
        assert!(rows(&library, "proton").is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_game_never_played_says_nothing_under_its_name() {
        let root = steam_root("unplayed");
        install(&root, "70", "Half-Life", None);
        let library = Library::load(&root, &[], &[]);

        assert_eq!(rows(&library, "half")[0].sub, "");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_game_shows_its_shortcuts_icon_or_the_one_steam_cached() {
        let root = steam_root("icons");
        install(&root, "70", "Half-Life", None);
        install(&root, "80", "Portal", None);
        let cached = root.join(format!("appcache/librarycache/80/{ICON_NAME}.jpg"));
        fs::create_dir_all(cached.parent().unwrap()).unwrap();
        fs::write(&cached, "").unwrap();
        let library = Library::load(&root, &[shortcut("70", "steam_icon_70")], &[]);

        assert_eq!(
            rows(&library, "half")[0].icon.as_deref(),
            Some("steam_icon_70")
        );
        assert_eq!(rows(&library, "portal")[0].icon.as_deref(), cached.to_str());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn shortcuts_of_apps_steam_knows_are_replaced_and_others_stay() {
        let root = steam_root("shortcuts");
        install(&root, "70", "Half-Life", None);
        let library = Library::load(&root, &[], &[]);

        assert!(library.replaces(&shortcut("70", "steam_icon_70")));
        assert!(library.replaces(&shortcut("90", "steam_icon_90")));
        assert!(!library.replaces(&shortcut("12345678901234567890", "added-by-hand")));
        assert!(!library.replaces(&Entry {
            exec: "steam".into(),
            ..Entry::default()
        }));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn with_no_library_no_shortcut_is_replaced() {
        let root = env::temp_dir().join(format!("mars-core-steam-{}-absent", process::id()));
        let library = Library::load(&root, &[], &[]);

        assert!(!library.replaces(&shortcut("70", "steam_icon_70")));
        assert!(rows(&library, "games").is_empty());
    }

    #[test]
    fn a_running_game_goes_to_its_window_and_stands_in_for_it() {
        let root = steam_root("running");
        install(&root, "70", "Half-Life", Some(1.0));
        let windows = [json!({"class": "steam_app_70", "address": "0xabc", "title": "HL"})];
        let library = Library::load(&root, &[], &windows);

        let found = rows(&library, "half");
        assert_eq!(found[0].kind, "Running");
        assert!(found[0].running);
        assert_eq!(found[0].act, Some(Act::focus_window("0xabc")));
        assert_eq!(found[0].sub, "");
        assert!(library.claimed.contains("window:0xabc"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn games_lists_the_most_recently_played_first() {
        let root = steam_root("listing");
        install(&root, "70", "Half-Life", Some(30.0));
        install(&root, "80", "Portal", Some(2.0));
        install(&root, "90", "Dota", None);
        let library = Library::load(&root, &[], &[]);

        assert_eq!(
            titles(&rows(&library, "games")),
            ["Portal", "Half-Life", "Dota"]
        );
        assert_eq!(titles(&rows(&library, "games port")), ["Portal"]);
        fs::remove_dir_all(root).unwrap();
    }
}
