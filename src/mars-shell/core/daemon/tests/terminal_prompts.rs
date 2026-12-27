#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use common::snap;
use common::terminal::{
    BASH_FILE, Desk, FISH_CONF, FISH_PROMPT, GHOSTTY_BASH_FILE, Ghostty, MARKER, SETTINGS, ask,
    done, shows,
};
use serde_json::{Value, json};

#[test]
fn each_shell_keeps_its_own_pick() {
    let desk = Desk::new("shells", "/usr/bin/zsh");
    let core = desk.start(Ghostty::Answers);
    done(&core, "terminal.prompt", json!({"id": "agnoster"}));
    desk.log_in_with("/usr/bin/bash");
    done(&core, "terminal.prompt", json!({"id": "arrow"}));
    let config = desk.path("prefix/share/mars/bash/ghostty-prompt.conf");
    assert_eq!(desk.read(BASH_FILE).as_deref(), Some("arrow\n"));
    assert_eq!(
        desk.read(GHOSTTY_BASH_FILE),
        Some(format!("config-file = {}\n", config.display()))
    );
    desk.log_in_with("/usr/bin/fish");
    done(&core, "terminal.prompt", json!({"id": "ys"}));
    let loads = "status get-file prompts/ys.fish 2>/dev/null | source\n\
                 functions -q fish_prompt; or status get-file functions/fish_prompt.fish | source\n";
    assert_eq!(desk.read(FISH_PROMPT), Some(format!("{MARKER}{loads}")));
    let settings = desk.read(SETTINGS).unwrap();
    for line in [
        "prompt = \"agnoster\"",
        "prompt_bash = \"arrow\"",
        "prompt_fish = \"ys\"",
    ] {
        assert!(settings.contains(line), "{line} in {settings}");
    }
    shows(&core, "terminal", "prompt", &json!("ys"));
    done(&core, "terminal.prompt", json!({"id": "default"}));
    assert_eq!(desk.read(FISH_PROMPT), None);
    desk.log_in_with("/usr/bin/bash");
    shows(&core, "terminal", "prompt", &json!("arrow"));
    done(&core, "terminal.prompt", json!({"id": "bash"}));
    assert_eq!(desk.read(BASH_FILE), None);
    assert_eq!(desk.read(GHOSTTY_BASH_FILE), None);
}

#[test]
fn a_fish_file_of_somebody_elses_is_neither_replaced_nor_deleted() {
    let desk = Desk::new("foreign", "/usr/bin/fish");
    let theirs = "function fish_prompt; end\n";
    desk.write(FISH_PROMPT, theirs);
    desk.write(FISH_CONF, theirs);
    let core = desk.start(Ghostty::Answers);
    for (verb, args, file) in [
        ("terminal.prompt", json!({"id": "ys"}), FISH_PROMPT),
        ("terminal.prompt", json!({"id": "default"}), FISH_PROMPT),
        ("terminal.set", json!({"suggest": false}), FISH_CONF),
    ] {
        let refused = ask(&core, verb, args).unwrap_err();
        assert_eq!(refused.code, "failed");
        assert!(refused.msg.contains(desk.path(file).to_str().unwrap()));
        assert_eq!(desk.read(file).as_deref(), Some(theirs));
    }
    assert_eq!(desk.read(SETTINGS), None);
}

#[test]
fn a_shell_without_a_list_offers_nothing() {
    let desk = Desk::new("nu", "/usr/bin/nu");
    let core = desk.start(Ghostty::Answers);
    shows(&core, "terminal.prompts", "shell", &json!("nu"));
    let prompts = snap(&core.socket(), "terminal.prompts");
    assert_eq!(prompts["listed"], false);
    assert_eq!(prompts["prompts"], json!([]));
    let refused = ask(&core, "terminal.prompt", json!({"id": "agnoster"})).unwrap_err();
    assert_eq!(refused.code, "not_found");
}

#[test]
fn a_prompt_of_ones_own_is_named_while_it_is_there() {
    let desk = Desk::new("own-prompt", "/usr/bin/bash");
    desk.write(".bashrc", "PS1='[\\u@\\h \\W]\\$ '\n");
    let core = desk.start(Ghostty::Answers);
    shows(&core, "terminal.prompts", "shell", &json!("bash"));
    assert_eq!(snap(&core.socket(), "terminal.prompts")["own"], Value::Null);
    desk.write(".bashrc", "PROMPT_COMMAND=mine\n");
    let own = json!({"file": ".bashrc", "by": "prompt_command"});
    shows(&core, "terminal.prompts", "own", &own);
}

#[test]
fn an_account_the_user_database_leaves_out_has_the_shell_it_runs() {
    let desk = Desk::new("no-entry", "/usr/bin/zsh");
    desk.write("root/etc/passwd", "");
    let core = desk.start(Ghostty::Answers);
    shows(&core, "terminal.prompts", "shell", &json!("bash"));
}
