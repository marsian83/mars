#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::fs;

use common::terminal::{
    BASH_FILE, Desk, FISH_CONF, FISH_PROMPT, GHOSTTY_BASH_FILE, GHOSTTY_FILE, Ghostty, MARKER,
    SETTINGS, ask, done, shows,
};
use common::{Core, snap};
use serde_json::json;

#[test]
fn nothing_is_written_or_asked_before_somebody_looks_or_chooses() {
    let desk = Desk::new("untouched", "/usr/bin/zsh");
    let core = desk.start(Ghostty::Answers);
    assert_eq!(desk.asked_ghostty(), 0);
    shows(&core, "terminal", "shell", &json!("zsh"));
    assert_eq!(
        snap(&core.socket(), "terminal"),
        json!({
            "shell": "zsh",
            "prompt": "robbyrussell",
            "text_size": "default",
            "cursor": "block",
            "cursor_blink": false,
            "suggest": true,
            "colour": true,
            "copy_on_select": false,
            "right_click": "menu",
            "notify": true,
            "notify_after": 10,
            "ask_before_closing": false,
        })
    );
    shows(&core, "terminal.prompts", "listed", &json!(true));
    for file in [
        GHOSTTY_FILE,
        BASH_FILE,
        GHOSTTY_BASH_FILE,
        SETTINGS,
        FISH_PROMPT,
        FISH_CONF,
    ] {
        assert_eq!(desk.read(file), None, "{file}");
    }
}

#[test]
fn each_row_has_its_line_and_the_default_takes_it_away() {
    let desk = Desk::new("rows", "/usr/bin/zsh");
    let core = desk.start(Ghostty::Answers);
    done(
        &core,
        "terminal.set",
        json!({
            "text_size": "large",
            "cursor": "underline",
            "cursor_blink": true,
            "copy_on_select": true,
            "right_click": "paste",
            "notify": false,
            "notify_after": 300,
            "ask_before_closing": true,
        }),
    );
    assert_eq!(
        desk.read(GHOSTTY_FILE).as_deref(),
        Some(
            "font-size = 11.5\ncursor-style = underline\ncursor-style-blink = true\n\
             copy-on-select = both\nright-click-action = paste\n\
             notify-on-command-finish = never\nnotify-on-command-finish-after = 5m\n\
             confirm-close-surface = true\n"
        )
    );
    shows(&core, "terminal", "notify_after", &json!(300));
    done(
        &core,
        "terminal.set",
        json!({
            "text_size": "default",
            "cursor": "block",
            "cursor_blink": false,
            "copy_on_select": false,
            "right_click": "menu",
            "notify": true,
            "notify_after": 10,
            "ask_before_closing": false,
        }),
    );
    assert_eq!(desk.read(GHOSTTY_FILE), None);
}

#[test]
fn the_persons_other_values_are_shown_and_stay() {
    let desk = Desk::new("own-values", "/usr/bin/zsh");
    desk.write(
        "own-ghostty",
        "font-size = 12\ncursor-style = bar\nright-click-action = copy\n",
    );
    let core = desk.start(Ghostty::Answers);
    done(&core, "terminal.set", json!({"cursor": "underline"}));
    assert_eq!(
        desk.read(GHOSTTY_FILE).as_deref(),
        Some("cursor-style = underline\n")
    );
    shows(&core, "terminal", "text_size", &json!("other"));
    shows(&core, "terminal", "right_click", &json!("other"));
    done(&core, "terminal.set", json!({"text_size": "default"}));
    assert_eq!(
        desk.read(GHOSTTY_FILE).as_deref(),
        Some("font-size = 10\ncursor-style = underline\n")
    );
    done(&core, "terminal.set", json!({"text_size": "small"}));
    done(&core, "terminal.set", json!({"cursor": "bar"}));
    assert_eq!(desk.read(GHOSTTY_FILE).as_deref(), Some("font-size = 9\n"));
    assert!(!desk.read(SETTINGS).unwrap().contains("cursor"));
    desk.write("own-ghostty", "cursor-style = underline\n");
    shows(&core, "terminal", "cursor", &json!("underline"));
}

#[test]
fn the_page_is_there_before_ghostty_has_answered() {
    let desk = Desk::new("late", "/usr/bin/zsh");
    desk.write("own-ghostty", "font-size = 12\n");
    let core = desk.start(Ghostty::AnswersOnceTold);
    assert_eq!(snap(&core.socket(), "terminal")["text_size"], "default");
    assert_eq!(snap(&core.socket(), "terminal.prompts")["shell"], "zsh");
    desk.write("may-answer", "");
    shows(&core, "terminal", "text_size", &json!("other"));
}

#[test]
fn a_wrong_key_or_value_writes_nothing() {
    let desk = Desk::new("wrong", "/usr/bin/zsh");
    let core = desk.start(Ghostty::Answers);
    for args in [
        json!({"cursor": "bar", "notify_after": 30}),
        json!({"prompt": "agnoster"}),
        json!({}),
    ] {
        let refused = ask(&core, "terminal.set", args).unwrap_err();
        assert_eq!(refused.code, "bad_request");
    }
    let unknown = ask(&core, "terminal.prompt", json!({"id": "nope"})).unwrap_err();
    assert_eq!(unknown.code, "not_found");
    assert_eq!(desk.read(SETTINGS), None);
    assert_eq!(desk.read(GHOSTTY_FILE), None);
}

#[test]
fn a_ghostty_that_fails_or_is_missing_leaves_marss_defaults() {
    for (name, ghostty) in [("fails", Ghostty::Fails), ("missing", Ghostty::Missing)] {
        let desk = Desk::new(name, "/usr/bin/zsh");
        desk.write("own-ghostty", "font-size = 12\n");
        let core = desk.start(ghostty);
        shows(&core, "terminal", "text_size", &json!("default"));
        done(&core, "terminal.set", json!({"cursor_blink": true}));
        assert_eq!(
            desk.read(GHOSTTY_FILE).as_deref(),
            Some("cursor-style-blink = true\n"),
            "{name}"
        );
    }
}

#[test]
fn a_ghostty_that_fails_drops_nothing_that_was_chosen() {
    let desk = Desk::new("keeps", "/usr/bin/zsh");
    desk.write("own-ghostty", "font-size = 12\n");
    let mut core = desk.start(Ghostty::Answers);
    done(&core, "terminal.set", json!({"text_size": "default"}));
    core.stop();
    let core = desk.start(Ghostty::Fails);
    done(&core, "terminal.set", json!({"cursor": "block"}));
    assert_eq!(
        desk.read(GHOSTTY_FILE).as_deref(),
        Some("font-size = 10\ncursor-style = block\n")
    );
}

#[test]
fn start_up_makes_the_files_match_the_settings() {
    let desk = Desk::new("start", "/usr/bin/fish");
    desk.write(
        SETTINGS,
        "[terminal]\ncursor = \"bar\"\nprompt_bash = \"arrow\"\nprompt_fish = \"ys\"\nsuggest = false\n",
    );
    desk.write(GHOSTTY_FILE, "cursor-style = underline\n");
    let mut core = desk.start(Ghostty::Answers);
    let config = desk.path("prefix/share/mars/bash/ghostty-prompt.conf");
    let loads = format!("config-file = {}\n", config.display());
    let caught_up = |core: &Core| drop(ask(core, "terminal.set", json!({})).unwrap_err());
    caught_up(&core);
    assert_eq!(
        desk.read(GHOSTTY_FILE).as_deref(),
        Some("cursor-style = bar\n")
    );
    assert_eq!(desk.read(BASH_FILE).as_deref(), Some("arrow\n"));
    assert_eq!(desk.read(GHOSTTY_BASH_FILE), Some(loads));
    assert!(desk.read(FISH_PROMPT).unwrap().contains("prompts/ys.fish"));
    assert!(desk.read(FISH_CONF).is_some());
    core.stop();
    let list = desk.path("prefix/share/mars/theme/prompts/fish.json");
    fs::rename(&list, list.with_extension("away")).unwrap();
    core.restart();
    caught_up(&core);
    assert!(desk.read(FISH_PROMPT).is_some());
    core.stop();
    fs::rename(list.with_extension("away"), &list).unwrap();
    desk.write(SETTINGS, "[terminal]\n");
    core.restart();
    caught_up(&core);
    for file in [GHOSTTY_FILE, BASH_FILE, FISH_PROMPT, FISH_CONF] {
        assert_eq!(desk.read(file), None, "{file}");
    }
    assert_eq!(desk.asked_ghostty(), 0);
}

#[test]
fn fish_suggestions_have_a_file_only_while_off() {
    let desk = Desk::new("suggest", "/usr/bin/fish");
    let core = desk.start(Ghostty::Answers);
    done(&core, "terminal.set", json!({"suggest": false}));
    assert_eq!(
        desk.read(FISH_CONF),
        Some(format!("{MARKER}set -g fish_autosuggestion_enabled 0\n"))
    );
    shows(&core, "terminal", "suggest", &json!(false));
    done(&core, "terminal.set", json!({"suggest": true}));
    assert_eq!(desk.read(FISH_CONF), None);
    done(&core, "terminal.set", json!({"suggest": false}));
    desk.log_in_with("/usr/bin/zsh");
    done(&core, "terminal.set", json!({"suggest": false}));
    assert_eq!(desk.read(FISH_CONF), None);
}
