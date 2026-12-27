#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::fs;
use std::time::Duration;

use common::calls;
use common::eventually;
use common::gamer::Gamer;
use common::gamer::GamesPage;
use common::gamer::LOCAL_CONFIG;
use common::gamer::STEAM_PLAY;
use common::gamer::told;
use common::snap;
use serde_json::Value;
use serde_json::json;

const SOON: Duration = Duration::from_secs(3);

#[test]
fn the_page_lists_the_games_and_what_runs_them_only_while_it_is_followed() {
    let gamer = Gamer::new("listed");
    gamer.install_steam();
    let core = gamer.core(&[]);
    assert_eq!(calls(&gamer.scripts), Vec::<String>::new());

    let page = GamesPage::opened(&core);
    let shown = page.shows(&core);
    assert_eq!(
        shown["games"],
        json!([
            {"id": "80", "name": "Harbour", "last_played": 200.0, "cover": null,
             "linux_build": false, "set_up": false, "pinned": null, "own": null},
            {"id": "70", "name": "Paper Boats", "last_played": 100.0, "cover": null,
             "linux_build": true, "set_up": false, "pinned": null, "own": null},
        ])
    );
    assert_eq!(
        shown["tools"],
        json!([{"key": "proton_9", "name": "Proton 9", "upscales": false}])
    );
    assert_eq!(shown["default_tool"], "proton_9");
    assert_eq!(shown["latest_dlss"], true);
    assert_eq!(shown["steam_ready"], true);
    assert_eq!(shown["overlay_app"], "pkg:mangohud");
    assert_eq!(shown["playing"], Value::Null);
    assert_eq!(calls(&gamer.scripts), ["mars-game --machine"]);

    drop(page);
    eventually(SOON, || snap(&core.socket(), "gamemode.games") == json!({}));
    let again = GamesPage::opened(&core);
    assert_eq!(again.shows(&core)["games"], shown["games"]);
    assert_eq!(calls(&gamer.scripts), ["mars-game --machine"]);
}

#[test]
fn setting_up_puts_mars_game_before_every_game_and_keeps_the_file_from_before() {
    let gamer = Gamer::new("closed");
    gamer.install_steam();
    let core = gamer.core(&[]);
    let page = GamesPage::opened(&core);

    let proton_choices = fs::read(gamer.steam_play_file()).unwrap();
    let set_up = json!({"set_up": true, "then": {"frame_limit": 60}});
    assert_eq!(told(&core, "gamemode.change_steam", set_up.clone()), Ok(()));
    let shown = page.shows(&core);
    assert_eq!(shown["games"][0]["set_up"], true);
    assert_eq!(shown["games"][1]["set_up"], true);
    assert_eq!(shown["every"]["frame_limit"], 60);
    for config in gamer.configs() {
        assert!(
            config.contains("\"LaunchOptions\"\t\t\"mars-game %command% -novid\"\n"),
            "{config}"
        );
        assert!(
            config.contains("\t\t\t\t\t\"80\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"LaunchOptions\"\t\t\"mars-game %command%\"\n\t\t\t\t\t}\n"),
            "{config}"
        );
        assert!(!config.contains("\"90\""), "{config}");
    }
    let backup = gamer.config_file("11").with_extension("vdf.mars-backup");
    assert_eq!(fs::read_to_string(backup).unwrap(), LOCAL_CONFIG);

    let before = gamer.configs();
    assert_eq!(told(&core, "gamemode.change_steam", set_up), Ok(()));
    assert_eq!(gamer.configs(), before);
    assert_eq!(fs::read(gamer.steam_play_file()).unwrap(), proton_choices);
    assert_eq!(calls(&gamer.bin), Vec::<String>::new());
}

#[test]
fn a_running_steam_is_closed_for_the_change_and_started_again() {
    let gamer = Gamer::new("running");
    gamer.install_steam();
    gamer.run_steam();
    let core = gamer.core(&[]);

    let one_game = json!({"run_with": {"game": "80", "tool": "proton_9"}});
    assert_eq!(told(&core, "gamemode.change_steam", one_game), Ok(()));
    eventually(SOON, || calls(&gamer.bin).len() == 2);
    assert_eq!(calls(&gamer.bin), ["steam -shutdown", "steam -silent"]);
    let scopes = gamer.user_manager.scopes();
    assert_eq!(scopes.len(), 1);
    assert!(scopes[0].unit.contains("-steam-"), "{}", scopes[0].unit);
    let page = GamesPage::opened(&core);
    assert_eq!(page.shows(&core)["games"][0]["pinned"], "proton_9");
    assert_eq!(page.shows(&core)["games"][1]["pinned"], Value::Null);
}

#[test]
fn a_change_that_is_there_already_leaves_steam_open() {
    let gamer = Gamer::new("unchanged");
    gamer.install_steam();
    gamer.run_steam();
    let core = gamer.core(&[]);
    let every_game = json!({"run_with": {"tool": "proton_9"}});
    assert_eq!(told(&core, "gamemode.change_steam", every_game), Ok(()));
    assert_eq!(calls(&gamer.bin), Vec::<String>::new());
}

#[test]
fn going_back_to_steams_own_choice_takes_the_pin_away() {
    let gamer = Gamer::new("unpinned");
    gamer.install_steam();
    let core = gamer.core(&[]);
    let page = GamesPage::opened(&core);
    for (asked, pinned) in [
        (json!({"game": "80", "tool": "proton_9"}), json!("proton_9")),
        (json!({"game": "80"}), Value::Null),
    ] {
        let change = json!({"run_with": asked});
        assert_eq!(told(&core, "gamemode.change_steam", change), Ok(()));
        assert_eq!(page.shows(&core)["games"][0]["pinned"], pinned);
    }
    let every_other = json!({"run_with": {}});
    assert_eq!(told(&core, "gamemode.change_steam", every_other), Ok(()));
    assert_eq!(page.shows(&core)["default_tool"], Value::Null);
}

#[test]
fn a_steam_file_that_cannot_be_read_is_left_as_it_is() {
    let gamer = Gamer::new("broken");
    gamer.install_steam();
    gamer.run_steam();
    let half = &LOCAL_CONFIG[..LOCAL_CONFIG.len() / 2];
    fs::write(gamer.config_file("22"), half).unwrap();
    fs::write(gamer.steam_play_file(), "").unwrap();
    let core = gamer.core(&[]);

    for change in [
        json!({"set_up": true, "then": {"frame_limit": 60}}),
        json!({"run_with": {"game": "80", "tool": "proton_9"}}),
    ] {
        let refused = told(&core, "gamemode.change_steam", change);
        assert_eq!(refused, Err("failed".to_string()));
    }
    assert_eq!(gamer.configs(), [LOCAL_CONFIG, half]);
    assert_eq!(fs::read_to_string(gamer.steam_play_file()).unwrap(), "");
    assert_eq!(gamer.desk.settings(), "");
    assert_eq!(calls(&gamer.bin), Vec::<String>::new());
}

#[test]
fn nothing_changes_while_a_game_is_played() {
    let gamer = Gamer::new("playing");
    gamer.install_steam();
    gamer.run_steam();
    gamer.process(
        1000,
        900,
        "reaper",
        "/s/reaper SteamLaunch AppId=70 -- /s/hl",
    );
    let core = gamer.core(&[]);

    let refused = told(&core, "gamemode.change_steam", json!({"set_up": true}));
    assert_eq!(refused, Err("playing".to_string()));
    assert_eq!(gamer.configs(), [LOCAL_CONFIG, LOCAL_CONFIG]);
    assert_eq!(calls(&gamer.bin), Vec::<String>::new());
}

#[test]
fn without_steam_or_only_watching_nothing_is_changed() {
    let absent = Gamer::new("absent");
    let core = absent.core(&[]);
    let page = GamesPage::opened(&core);
    assert_eq!(page.shows(&core)["games"], json!([]));
    assert_eq!(page.shows(&core)["steam_ready"], false);
    assert_eq!(snap(&core.socket(), "gamemode")["steam_installed"], false);

    let watching = Gamer::new("watching");
    watching.install_steam();
    let core = watching.core(&["--observe"]);
    for verb in ["gamemode.change_steam", "gamemode.restart_game"] {
        let refused = told(&core, verb, json!({"set_up": true}));
        assert_eq!(refused, Err("denied".to_string()), "{verb}");
    }
    assert_eq!(watching.configs(), [LOCAL_CONFIG, LOCAL_CONFIG]);
    let steam_play = fs::read_to_string(watching.steam_play_file()).unwrap();
    assert_eq!(steam_play, STEAM_PLAY);
}
