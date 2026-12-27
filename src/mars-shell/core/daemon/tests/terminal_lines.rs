#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::fs;
use std::os::unix::fs::symlink;

use common::terminal::{Desk, Ghostty, shows};
use common::{Core, LONG_WAIT, until};
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use mars_core_proto::mirror::Mirror;
use serde_json::{Value, json};

const LINES: &str = "terminal.lines";
const OWN_GHOSTTY: &str = ".config/ghostty/config";
const WHAT_GHOSTTY_SHOWS: &str = "own-ghostty";
const MARS_GHOSTTY: &str = "prefix/share/mars/ghostty/config";
const ZSHRC: &str = ".zshrc";
const THEME: &str = "config-file = ?~/.config/mars/theme/ghostty";
const TERMINAL: &str = "config-file = ?~/.config/mars/theme/ghostty-terminal";
const BASH: &str = "config-file = ?~/.config/mars/theme/ghostty-bash";
const PROMPT_CURSOR: &str = "shell-integration-features = no-cursor";

struct Follower {
    client: Client,
    mirror: Mirror,
}

impl Follower {
    fn of(core: &Core) -> Follower {
        let mut client = core.client(Role::Ctl);
        client.sub(&[LINES]).unwrap().unwrap();
        Follower {
            client,
            mirror: Mirror::new(),
        }
    }

    #[track_caller]
    fn sees(&mut self, key: &str, value: &Value) {
        while self.mirror.get(LINES).map(|shown| &shown[key]) != Some(value) {
            let news = until(&mut self.client, LONG_WAIT, |_| true);
            self.mirror
                .apply(&news)
                .expect("each message follows the last");
        }
    }
}

fn line(text: &str) -> Value {
    let does = match text {
        "font-family =" => "lets_go_of_the_font",
        PROMPT_CURSOR => "lets_go_of_the_cursor",
        _ => "loads_ours",
    };
    json!({"text": text, "does": does})
}

fn in_file(file: &str, lines: &[&str]) -> Value {
    let lines: Vec<Value> = lines.iter().map(|text| line(text)).collect();
    json!({"file": file, "lines": lines})
}

fn in_ghostty(lines: &[&str]) -> Value {
    in_file("~/.config/ghostty/config", lines)
}

fn in_zshrc(desk: &Desk) -> Value {
    in_file("~/.zshrc", &[&desk.zsh_line()])
}

#[test]
fn who_loads_marss_files_misses_nothing_and_ghostty_is_not_asked() {
    let desk = Desk::new("lines-none", "/usr/bin/zsh");
    desk.write(MARS_GHOSTTY, "font-size = 10\n");
    let mars_ghostty = desk.path(MARS_GHOSTTY);
    desk.write(
        OWN_GHOSTTY,
        &format!("config-file = {}\n", mars_ghostty.display()),
    );
    desk.write(ZSHRC, "source /usr/share/mars/zsh/zshrc\n");
    let core = desk.start(Ghostty::Answers);
    let mut follower = Follower::of(&core);
    for key in ["theme", "terminal", "bash", "zsh"] {
        shows(&core, LINES, key, &Value::Null);
    }
    desk.write(ZSHRC, "ls\n");
    follower.sees("zsh", &in_zshrc(&desk));
    assert_eq!(desk.asked_ghostty(), 0);
}

#[test]
fn a_pasted_line_is_noticed() {
    let desk = Desk::new("lines-pasted", "/usr/bin/zsh");
    desk.write(OWN_GHOSTTY, "font-size = 17\n");
    desk.write(WHAT_GHOSTTY_SHOWS, "font-size = 17\n");
    desk.write(ZSHRC, "ls\n");
    let core = desk.start(Ghostty::Answers);
    let mut follower = Follower::of(&core);
    follower.sees("theme", &in_ghostty(&[THEME]));
    follower.sees("terminal", &in_ghostty(&[TERMINAL, PROMPT_CURSOR]));
    let loaded = desk.path(".config/mars/theme/ghostty");
    let shown = format!("font-size = 17\nconfig-file = ?{}\n", loaded.display());
    desk.write(WHAT_GHOSTTY_SHOWS, &shown);
    desk.write(
        OWN_GHOSTTY,
        "font-size = 17\nconfig-file = ?~/.config/mars/theme/ghostty\n",
    );
    follower.sees("theme", &Value::Null);
    follower.sees("terminal", &in_ghostty(&[TERMINAL, PROMPT_CURSOR]));
    desk.write(ZSHRC, &format!("{}\nls\n", desk.zsh_line()));
    follower.sees("zsh", &Value::Null);
}

#[test]
fn a_line_pasted_into_the_file_a_link_leads_to_is_noticed() {
    let desk = Desk::new("lines-linked", "/usr/bin/zsh");
    desk.write("dots/zshrc", "ls\n");
    desk.write(".hushlogin", "");
    symlink(desk.path("dots/zshrc"), desk.path(ZSHRC)).unwrap();
    let core = desk.start(Ghostty::Missing);
    let mut follower = Follower::of(&core);
    follower.sees("zsh", &in_zshrc(&desk));
    desk.write("dots/zshrc", &desk.zsh_line());
    follower.sees("zsh", &Value::Null);
}

#[test]
fn a_ghostty_folder_put_in_place_of_another_is_noticed() {
    let desk = Desk::new("lines-replaced", "/usr/bin/zsh");
    desk.write(OWN_GHOSTTY, "font-size = 17\n");
    desk.write(WHAT_GHOSTTY_SHOWS, "font-size = 17\n");
    let core = desk.start(Ghostty::Answers);
    let mut follower = Follower::of(&core);
    follower.sees("theme", &in_ghostty(&[THEME]));
    fs::remove_dir_all(desk.path(".config/ghostty")).unwrap();
    follower.sees("theme", &Value::Null);
    desk.write(OWN_GHOSTTY, "font-size = 18\n");
    follower.sees("theme", &in_ghostty(&[THEME]));
}

#[test]
fn a_ghostty_that_stops_answering_leaves_what_was_found() {
    let desk = Desk::new("lines-stops", "/usr/bin/zsh");
    desk.write(OWN_GHOSTTY, "font-size = 17\n");
    desk.write(WHAT_GHOSTTY_SHOWS, "font-size = 17\n");
    desk.write(ZSHRC, "ls\n");
    let core = desk.start(Ghostty::Answers);
    let mut follower = Follower::of(&core);
    follower.sees("theme", &in_ghostty(&[THEME]));
    follower.sees("zsh", &in_zshrc(&desk));
    desk.write("bin/ghostty", "#!/bin/sh\nexit 1\n");
    desk.write(ZSHRC, &desk.zsh_line());
    follower.sees("zsh", &Value::Null);
    follower.sees("theme", &in_ghostty(&[THEME]));
}

#[test]
fn a_file_saved_by_renaming_is_noticed() {
    let desk = Desk::new("lines-renamed", "/usr/bin/zsh");
    desk.write(ZSHRC, "ls\n");
    let core = desk.start(Ghostty::Missing);
    let mut follower = Follower::of(&core);
    follower.sees("zsh", &in_zshrc(&desk));
    desk.write(".zshrc.new", &desk.zsh_line());
    fs::rename(desk.path(".zshrc.new"), desk.path(ZSHRC)).unwrap();
    follower.sees("zsh", &Value::Null);
}

#[test]
fn a_font_of_ones_own_has_to_go_for_the_picked_one() {
    let desk = Desk::new("lines-font", "/usr/bin/zsh");
    desk.write(OWN_GHOSTTY, "font-family = Alpha\n");
    desk.write(WHAT_GHOSTTY_SHOWS, "font-family = Alpha\n");
    let core = desk.start(Ghostty::Answers);
    shows(
        &core,
        LINES,
        "theme",
        &in_ghostty(&["font-family =", THEME]),
    );
}

#[test]
fn a_file_loaded_through_a_linked_folder_counts() {
    let desk = Desk::new("lines-linked-folder", "/usr/bin/zsh");
    desk.write("dots/mars/theme/ghostty", "");
    desk.write("dots/ghostty/config", "font-size = 17\n");
    symlink(desk.path("dots"), desk.path(".config")).unwrap();
    let loaded = desk.path("dots/mars/theme/ghostty");
    desk.write(
        WHAT_GHOSTTY_SHOWS,
        &format!("config-file = {}\n", loaded.display()),
    );
    let core = desk.start(Ghostty::Answers);
    shows(
        &core,
        LINES,
        "terminal",
        &in_ghostty(&[TERMINAL, PROMPT_CURSOR]),
    );
    shows(&core, LINES, "theme", &Value::Null);
}

#[test]
fn bash_prompts_need_a_line_of_their_own() {
    let desk = Desk::new("lines-bash", "/usr/bin/bash");
    desk.write(OWN_GHOSTTY, "font-size = 17\n");
    desk.write(ZSHRC, "ls\n");
    let core = desk.start(Ghostty::Answers);
    shows(
        &core,
        LINES,
        "terminal",
        &in_ghostty(&[TERMINAL, PROMPT_CURSOR]),
    );
    shows(&core, LINES, "bash", &in_ghostty(&[BASH]));
    shows(&core, LINES, "zsh", &Value::Null);
}

#[test]
fn a_ghostty_that_cannot_answer_is_not_said_to_miss_anything() {
    let desk = Desk::new("lines-fails", "/usr/bin/zsh");
    desk.write(OWN_GHOSTTY, "font-size = 17\n");
    desk.write(ZSHRC, "ls\n");
    let core = desk.start(Ghostty::Fails);
    let mut follower = Follower::of(&core);
    follower.sees("zsh", &in_zshrc(&desk));
    shows(&core, LINES, "theme", &Value::Null);
    shows(&core, LINES, "terminal", &Value::Null);
}
