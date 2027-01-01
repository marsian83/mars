#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::time::Duration;

use common::SHORT_WAIT;
use common::eventually;
use common::files::Watcher;
use common::screens::DELL;
use common::screens::PANEL;
use common::screens::SOON;
use common::screens::Screens;
use common::screens::TODAYS_FILE;
use common::screens::arranged;
use common::screens::arrangement;
use common::screens::ask;
use common::screens::fixture;
use common::screens::ready;
use common::screens::thing;
use common::screens::wait_for_things;
use mars_core_proto::Role;
use mars_core_proto::ToCore;
use serde_json::json;

const A_TRIAL_AND_MORE: Duration = Duration::from_secs(14);

#[test]
fn todays_monitors_lua_is_imported_and_rewritten() {
    let screens = Screens::new("import", "desk.json");
    screens.write_config("hypr/monitors.lua", TODAYS_FILE);
    let core = screens.core("arrangement", &[], &[]);
    let state = ready(&core, 2);
    assert_eq!(state["mirroring"], true);
    assert_eq!(
        state["choices"],
        json!({"lid": "keep", "new_screen": "ask", "remember": true,
               "quiet_while_mirroring": true})
    );
    assert!(state.get("trying").is_none());
    let panel = thing(&state, PANEL);
    assert_eq!(panel["connector"], "eDP-1");
    assert_eq!(panel["name"], "Built-in display");
    assert_eq!(panel["label"], "Built-in");
    assert_eq!(panel["detail"], "14-inch");
    assert_eq!(panel["internal"], true);
    assert_eq!(panel["use"], "main");
    assert_eq!(
        (panel["x"].clone(), panel["y"].clone()),
        (json!(0), json!(0))
    );
    assert_eq!(
        (panel["width"].clone(), panel["height"].clone()),
        (json!(1800), json!(1125))
    );
    let best = usize::try_from(panel["best"].as_u64().unwrap()).unwrap();
    assert_eq!(panel["sizes"][best]["scale"], 1.6);
    assert_eq!(panel["size"], panel["best"]);
    assert_eq!(panel["sizes"].as_array().unwrap().len(), 5);
    assert_eq!(
        panel["sizes"][0],
        json!({"scale": 2.0, "width": 1440, "height": 900})
    );
    assert_eq!(
        panel["resolutions"],
        json!([{"key": "2880x1800", "width": 2880, "height": 1800}])
    );
    assert_eq!(panel["rates"], json!([120.0]));
    assert_eq!(
        panel["smooth"],
        json!({"capable": true, "on": true, "at_next_login": false})
    );
    assert_eq!(panel["hdr"], json!({"capable": true, "on": false}));
    assert_eq!(panel["depth"], 8);
    assert_eq!(panel["colour"], "vivid");
    assert_eq!(panel["workspaces"], "any");
    assert_eq!(panel["backlight"], true);
    assert!(panel.get("profile").is_none());
    let dell = thing(&state, DELL);
    assert_eq!(dell["name"], "DELL U2723QE");
    assert_eq!(dell["detail"], "27-inch · DisplayPort");
    assert_eq!(dell["use"], "mirror");
    assert_eq!(dell["rates"], json!([60.0, 59.94, 30.0]));
    assert_eq!(dell["resolutions"].as_array().unwrap().len(), 3);
    let lua = screens.config("hypr/monitors.lua");
    assert!(lua.starts_with("-- Written by mars-core"), "{lua}");
    assert!(lua.contains("    mirror = \"eDP-1\",\n"), "{lua}");
    assert!(arranged(&screens).contains("lid = \"keep\""));
    eventually(SOON, || !screens.evals().is_empty());
}

#[test]
fn place_and_main_are_applied_and_saved() {
    let screens = Screens::new("place", "desk.json");
    let core = screens.core("arrangement", &[], &[]);
    let state = ready(&core, 2);
    assert_eq!(state["things"][0]["id"], PANEL, "the built-in screen first");
    assert_eq!(state["things"][1]["id"], DELL);
    assert_eq!(
        thing(&state, DELL)["use"],
        "extend",
        "an unknown screen extends while asked"
    );
    let mut ui = core.client(Role::Ui);

    ask(
        &mut ui,
        "arrangement.place",
        json!({"id": DELL, "x": -2560, "y": 0}),
    )
    .unwrap();
    let state = arrangement(&core);
    assert_eq!(
        (
            thing(&state, DELL)["x"].clone(),
            thing(&state, PANEL)["x"].clone()
        ),
        (json!(0), json!(2560))
    );
    assert!(
        screens
            .evals()
            .last()
            .unwrap()
            .contains(r#"output = "DP-1", mode = "3840x2160@60.00", position = "0x0""#)
    );
    assert!(
        screens
            .config("hypr/monitors.lua")
            .contains("position = \"2560x315\"")
    );

    ask(&mut ui, "arrangement.main", json!({"id": DELL})).unwrap();
    let state = arrangement(&core);
    assert_eq!(thing(&state, DELL)["use"], "main");
    assert_eq!(thing(&state, PANEL)["use"], "extend");
    assert!(
        screens
            .evals()
            .last()
            .unwrap()
            .contains(r#"workspace = "1", monitor = "DP-1""#)
    );
}

#[test]
fn a_kept_trial_is_saved_and_no_other_is_tried_meanwhile() {
    let screens = Screens::new("keep", "desk.json");
    let core = screens.core("arrangement", &[], &[]);
    wait_for_things(&core, 2);
    let mut ui = core.client(Role::Ui);

    ask(
        &mut ui,
        "arrangement.use",
        json!({"id": DELL, "use": "mirror"}),
    )
    .unwrap();
    let state = arrangement(&core);
    assert_eq!(state["trying"]["left"], 10);
    assert_eq!(thing(&state, DELL)["use"], "mirror");
    assert!(
        arranged(&screens).contains("use = \"extend\""),
        "a tried change is not saved"
    );
    assert_eq!(
        ask(&mut ui, "arrangement.set", json!({"id": PANEL, "depth": 8})),
        Err("trying".into())
    );
    ask(&mut ui, "arrangement.keep", json!({})).unwrap();
    let state = arrangement(&core);
    assert!(state.get("trying").is_none());
    assert!(arranged(&screens).contains("use = \"mirror\""));
    assert!(
        screens
            .config("hypr/monitors.lua")
            .contains("mirror = \"eDP-1\"")
    );
}

#[test]
fn a_colour_profile_is_set_and_cleared() {
    let screens = Screens::new("profile", "desk.json");
    let core = screens.core("arrangement", &[], &[]);
    wait_for_things(&core, 2);
    let mut ui = core.client(Role::Ui);

    let profile = "/usr/share/color/icc/dell.icc";
    ask(
        &mut ui,
        "arrangement.profile",
        json!({"id": DELL, "path": profile}),
    )
    .unwrap();
    assert_eq!(thing(&arrangement(&core), DELL)["profile"], "dell.icc");
    assert!(
        screens
            .evals()
            .last()
            .unwrap()
            .contains(&format!("icc = \"{profile}\""))
    );
    ask(&mut ui, "arrangement.profile", json!({"id": DELL})).unwrap();
    assert!(thing(&arrangement(&core), DELL).get("profile").is_none());
    assert_eq!(
        ask(
            &mut ui,
            "arrangement.profile",
            json!({"id": DELL, "path": "dell.icc"})
        ),
        Err("bad_request".into())
    );
}

#[test]
fn a_chosen_profile_whose_name_is_not_text_is_refused() {
    let screens = Screens::new("profile-bytes", "desk.json");
    let core = screens.core("arrangement,files", &[], &[]);
    wait_for_things(&core, 2);
    fs::write(
        screens.root.join(OsStr::from_bytes(b"caf\xe9.icc")),
        "profile",
    )
    .unwrap();
    let mut page = Watcher::new(&core, Role::Ui);
    page.follow("prompts");
    let mut asking = core.client(Role::Ctl);
    asking
        .send(&ToCore::Cmd {
            id: Some("choose".into()),
            verb: "arrangement.profile.choose".into(),
            args: json!({"id": DELL}),
        })
        .unwrap();
    let picks = page.until("prompts", SHORT_WAIT, |rows| {
        rows.as_array().is_some_and(|rows| !rows.is_empty())
    });
    let picked = format!("\0{}/caf%E9.icc", screens.root.display());
    page.client
        .call(
            "prompt.answer",
            json!({"id": picks[0]["id"], "paths": [picked]}),
        )
        .unwrap()
        .unwrap();
    let refused = asking.reply("choose").unwrap().unwrap_err();
    assert_eq!(refused.code, "bad_request");
    assert!(refused.msg.contains("Rename it"), "{}", refused.msg);
    assert!(thing(&arrangement(&core), DELL).get("profile").is_none());
}

#[test]
fn a_trial_goes_back_by_itself_and_when_asked() {
    let screens = Screens::new("trial", "desk.json");
    let core = screens.core("arrangement", &[], &[]);
    wait_for_things(&core, 2);
    let mut ui = core.client(Role::Ui);

    ask(
        &mut ui,
        "arrangement.set",
        json!({"id": DELL, "resolution": "1920x1080"}),
    )
    .unwrap();
    assert_eq!(thing(&arrangement(&core), DELL)["resolution"], "1920x1080");
    ask(&mut ui, "arrangement.revert", json!({})).unwrap();
    let state_after = arrangement(&core);
    assert!(state_after.get("trying").is_none());
    assert_eq!(thing(&state_after, DELL)["resolution"], "3840x2160");
    assert!(screens.evals().last().unwrap().contains("3840x2160@60.00"));

    ask(
        &mut ui,
        "arrangement.use",
        json!({"id": DELL, "use": "off"}),
    )
    .unwrap();
    let evals_while_trying = screens.evals().len();
    eventually(SOON, || {
        arrangement(&core)["trying"]["left"]
            .as_u64()
            .is_some_and(|left| left < 10)
    });
    eventually(A_TRIAL_AND_MORE, || {
        arrangement(&core).get("trying").is_none()
    });
    assert_eq!(thing(&arrangement(&core), DELL)["use"], "extend");
    assert_eq!(screens.evals().len(), evals_while_trying + 1);
    assert!(!screens.evals().last().unwrap().contains("disabled"));
    assert!(!arranged(&screens).contains("use = \"off\""));
}

#[test]
fn a_restarted_core_puts_the_saved_layout_back() {
    let screens = Screens::new("restart", "desk.json");
    let mut core = screens.core("arrangement", &[], &[]);
    wait_for_things(&core, 2);
    let mut ui = core.client(Role::Ui);
    ask(
        &mut ui,
        "arrangement.use",
        json!({"id": DELL, "use": "off"}),
    )
    .unwrap();
    assert!(screens.evals().last().unwrap().contains("disabled = true"));
    drop(ui);
    core.restart();
    eventually(SOON, || {
        screens
            .evals()
            .last()
            .is_some_and(|code| !code.contains("disabled"))
    });
    let state = ready(&core, 2);
    assert!(state.get("trying").is_none());
    assert_eq!(thing(&state, DELL)["use"], "extend");
}

#[test]
fn the_last_lit_screen_stays_lit() {
    let screens = Screens::new("last", "laptop.json");
    let core = screens.core("arrangement", &[], &[]);
    wait_for_things(&core, 1);
    let mut ui = core.client(Role::Ui);
    for wanted in ["off", "mirror", "extend"] {
        assert_eq!(
            ask(
                &mut ui,
                "arrangement.use",
                json!({"id": PANEL, "use": wanted})
            ),
            Err("last_screen".into()),
            "{wanted}"
        );
    }
    assert_eq!(
        ask(
            &mut ui,
            "arrangement.use",
            json!({"id": "nobody", "use": "off"})
        ),
        Err("unknown_thing".into())
    );
    assert_eq!(
        ask(
            &mut ui,
            "arrangement.set",
            json!({"id": PANEL, "size": 0, "depth": 8})
        ),
        Err("bad_request".into())
    );
}

#[test]
fn a_known_set_comes_back_as_it_was_and_a_new_screen_follows_the_choice() {
    let screens = Screens::new("hotplug", "laptop.json");
    let core = screens.core("arrangement", &[], &[]);
    wait_for_things(&core, 1);
    let mut ui = core.client(Role::Ui);
    ask(
        &mut ui,
        "arrangement.choose",
        json!({"new_screen": "mirror"}),
    )
    .unwrap();

    screens.connect("desk.json");
    let state = ready(&core, 2);
    assert_eq!(thing(&state, DELL)["use"], "mirror");
    assert!(
        screens
            .evals()
            .last()
            .unwrap()
            .contains(r#"mirror = "eDP-1""#)
    );

    ask(
        &mut ui,
        "arrangement.use",
        json!({"id": DELL, "use": "extend"}),
    )
    .unwrap();
    ask(
        &mut ui,
        "arrangement.place",
        json!({"id": DELL, "x": -2560, "y": 0}),
    )
    .unwrap();

    screens.connect("laptop.json");
    let alone = ready(&core, 1);
    assert_eq!(thing(&alone, PANEL)["x"], 0);

    screens.connect("desk.json");
    let back = ready(&core, 2);
    assert_eq!(thing(&back, DELL)["use"], "extend");
    assert_eq!(thing(&back, DELL)["x"], 0);
    assert_eq!(thing(&back, PANEL)["x"], 2560);
}

#[test]
fn a_shut_lid_turns_the_panel_off_once_another_screen_stands_alone() {
    let screens = Screens::new("lid", "laptop.json");
    screens.set_lid("closed");
    let core = screens.core("arrangement", &[], &[]);
    wait_for_things(&core, 1);
    let mut desk = fixture("desk.json");
    desk[1]["x"] = json!(4000);
    screens.connect_these(desk);
    let state = ready(&core, 2);
    assert_eq!(thing(&state, PANEL)["use"], "main");
    eventually(SOON, || {
        screens
            .evals()
            .last()
            .is_some_and(|code| code.contains("DP-1"))
    });
    let code = screens.evals().last().unwrap().clone();
    let external = code.find("\"DP-1\"").unwrap();
    let panel = code.find("\"eDP-1\"").unwrap();
    assert!(external < panel);
    assert!(code[panel..].contains("disabled = true"));
}

#[test]
fn an_opened_lid_lights_the_panel_beside_a_screen_that_stayed_lit() {
    let screens = Screens::new("lid-opened", "laptop.json");
    screens.set_lid("closed");
    let core = screens.core("arrangement", &[], &[]);
    wait_for_things(&core, 1);
    let mut desk = fixture("desk.json");
    desk[1]["x"] = json!(4000);
    screens.connect_these(desk);
    wait_for_things(&core, 2);
    eventually(SOON, || !screens.lit("eDP-1"));
    screens.lid_moved(&core, "open");
    eventually(SOON, || screens.lit("eDP-1"));
    assert!(screens.lit("DP-1"));
}

#[test]
fn an_observing_core_shows_the_screens_and_changes_nothing() {
    let screens = Screens::new("observe", "desk.json");
    screens.write_config("hypr/monitors.lua", TODAYS_FILE);
    let core = screens.core("arrangement", &["--observe"], &[]);
    wait_for_things(&core, 2);
    let mut ui = core.client(Role::Ui);
    for (verb, args) in [
        ("arrangement.place", json!({"id": DELL, "x": 0, "y": 0})),
        ("arrangement.main", json!({"id": DELL})),
        ("arrangement.use", json!({"id": DELL, "use": "off"})),
        ("arrangement.set", json!({"id": DELL, "size": 0})),
        ("arrangement.profile", json!({"id": DELL})),
        ("arrangement.profile.choose", json!({"id": DELL})),
        ("arrangement.keep", json!({})),
        ("arrangement.revert", json!({})),
        ("arrangement.choose", json!({"lid": "sleep"})),
        (
            "arrangement.answered",
            json!({"id": 1, "key": format!("mirror:{DELL}")}),
        ),
    ] {
        assert_eq!(ask(&mut ui, verb, args), Err("denied".into()), "{verb}");
    }
    assert!(screens.evals().is_empty());
    assert_eq!(arranged(&screens), "");
    assert_eq!(screens.config("hypr/monitors.lua"), TODAYS_FILE);
}
