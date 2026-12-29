use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

use serde_json::Value;

use super::files::Tail;
use super::session::Session;

pub(super) const CLIENTS_TOPIC: &str = "hypr.clients";
pub(super) const ACTIVE_TOPIC: &str = "hypr.active";
const VSCODE_CLASSES: [&str; 4] = ["com.microsoft.vscode", "code", "code-oss", "vscodium"];
const TITLE_SEPARATOR: &str = " · ";
const DEFAULT_TITLE_SUFFIX: &str = " - Visual Studio Code";
const DEFAULT_TITLE_SEPARATOR: &str = " - ";
const REMOTE_MARK: &str = " [SSH: ";
const WINDOW_NOTE_MARK: &str = " [";
const CUT_TAB_MARK: char = '…';
const NEVER_FOCUSED: i64 = 1 << 30;
const MOST_ANCESTORS: usize = 32;
const VERSION_PREFIX_CHARS: usize = 4;
const PRODUCT_JSON: &str = "resources/app/product.json";
const OPEN_LINK: &str = "vscode://anthropic.claude-code/open?session=";
const HYPRLAND_FULLSCREEN_BIT: i64 = 2;
const UNNAMED_TERMINAL_CHAT: &str = "Claude Code";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Window {
    pub address: String,
    pub pid: i64,
}

fn parts(title: &str) -> (String, String) {
    let title = title.trim();
    if let Some(rest) = title.strip_suffix(DEFAULT_TITLE_SUFFIX) {
        let pieces: Vec<&str> = rest.split(DEFAULT_TITLE_SEPARATOR).collect();
        if let Some((root, tab)) = pieces.split_last() {
            return ((*root).to_string(), tab.join(DEFAULT_TITLE_SEPARATOR));
        }
    }
    match title.split_once(TITLE_SEPARATOR) {
        Some((root, tab)) => (root.to_string(), tab.to_string()),
        None => (title.to_string(), String::new()),
    }
}

fn folder_and_tab(title: &str) -> (String, String) {
    let (root, tab) = parts(title);
    let folder = root
        .split(WINDOW_NOTE_MARK)
        .next()
        .unwrap_or_default()
        .to_string();
    (folder, tab)
}

pub(super) fn remote_host(title: &str) -> String {
    let (root, _) = parts(title);
    root.split_once(REMOTE_MARK)
        .map(|(_, rest)| {
            rest.split(']')
                .next()
                .unwrap_or_default()
                .trim()
                .to_string()
        })
        .unwrap_or_default()
}

fn folders(cwd: &str, home: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut path = Path::new(cwd.trim_end_matches('/'));
    while !path.as_os_str().is_empty() && path != Path::new("/") && path != Path::new(home) {
        let Some(name) = path.file_name() else { break };
        names.push(name.to_string_lossy().into_owned());
        let Some(parent) = path.parent() else { break };
        path = parent;
    }
    names
}

fn collapsed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn same_tab(tab: &str, title: &str) -> bool {
    let (tab, title) = (collapsed(tab), collapsed(title));
    if tab.is_empty() || title.is_empty() {
        return false;
    }
    match tab.strip_suffix(CUT_TAB_MARK) {
        Some(start) => !start.is_empty() && title.starts_with(start),
        None => tab == title,
    }
}

fn window_of_value(window: &Value) -> Option<Window> {
    Some(Window {
        address: window.get("id")?.as_str()?.to_string(),
        pid: window.get("pid").and_then(Value::as_i64).unwrap_or(0),
    })
}

fn focus_order(window: &Value) -> i64 {
    window
        .get("focus_history")
        .and_then(Value::as_i64)
        .unwrap_or(NEVER_FOCUSED)
}

pub(super) fn window_title(window: &Value) -> &str {
    window.get("title").and_then(Value::as_str).unwrap_or("")
}

fn is_vscode_class(class: &str) -> bool {
    VSCODE_CLASSES.contains(&class.to_lowercase().as_str())
}

pub(super) fn is_vscode(window: &Value) -> bool {
    is_vscode_class(window.get("class").and_then(Value::as_str).unwrap_or(""))
}

fn vscode_window(session: &Session, title: &str, windows: &[Value], home: &str) -> Option<Window> {
    let code: Vec<&Value> = windows
        .iter()
        .filter(|w| is_vscode(w) && remote_host(window_title(w)) == session.host)
        .collect();
    let names = folders(&session.cwd, home);
    let mut ours: Vec<(usize, i64, &Value)> = Vec::new();
    for window in &code {
        let (folder, tab) = folder_and_tab(window_title(window));
        let Some(depth) = names.iter().position(|name| *name == folder) else {
            continue;
        };
        if same_tab(&tab, title) {
            return window_of_value(window);
        }
        ours.push((depth, focus_order(window), window));
    }
    if let Some((_, _, window)) = ours.iter().min_by_key(|(depth, focus, _)| (*depth, *focus)) {
        return window_of_value(window);
    }
    match code.as_slice() {
        [only] => window_of_value(only),
        _ => None,
    }
}

fn ancestors(pid: i64) -> Vec<i64> {
    let mut chain = Vec::new();
    let mut pid = pid;
    while pid > 1 && chain.len() < MOST_ANCESTORS {
        chain.push(pid);
        let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
            break;
        };
        let Some(parent) = stat
            .rsplit_once(')')
            .and_then(|(_, after)| after.split_whitespace().nth(1))
            .and_then(|field| field.parse().ok())
        else {
            break;
        };
        pid = parent;
    }
    chain
}

fn is_process_of(window: &Value, pids: &[i64]) -> bool {
    window
        .get("pid")
        .and_then(Value::as_i64)
        .is_some_and(|pid| pids.contains(&pid))
}

fn terminal_window(session: &Session, title: &str, windows: &[Value]) -> Option<Window> {
    if !session.host.is_empty() {
        return None;
    }
    let up = ancestors(i64::from(session.pid));
    let mut mine: Vec<&Value> = windows.iter().filter(|w| is_process_of(w, &up)).collect();
    if mine.len() > 1 && !title.is_empty() {
        let named: Vec<&Value> = mine
            .iter()
            .copied()
            .filter(|w| window_title(w).contains(title))
            .collect();
        if !named.is_empty() {
            mine = named;
        }
    }
    mine.sort_by_key(|w| focus_order(w));
    mine.first().and_then(|w| window_of_value(w))
}

#[must_use]
pub(super) fn is_fullscreen(active: &Value) -> bool {
    active
        .get("fullscreen")
        .and_then(Value::as_i64)
        .is_some_and(|mode| mode & HYPRLAND_FULLSCREEN_BIT != 0)
}

#[must_use]
pub(super) fn in_front<'session>(
    list: &'session [Session],
    tails: &HashMap<String, Tail>,
    active: &Value,
    home: &str,
) -> Option<&'session Session> {
    let named: Vec<&Session> = list
        .iter()
        .filter(|session| {
            tails
                .get(&session.id)
                .is_some_and(|tail| shows_the_chat(active, session, tail, home))
        })
        .collect();
    let shown = if named.is_empty() {
        list.iter()
            .filter(|session| runs_in_its_terminal(active, session, home))
            .collect()
    } else {
        named
    };
    match shown.as_slice() {
        [only] => Some(only),
        _ => None,
    }
}

fn shows_the_chat(window: &Value, session: &Session, tail: &Tail, home: &str) -> bool {
    if session.started_from_afar() {
        false
    } else if session.in_vscode() {
        vscode_shows(window, session, &tail.title, home)
    } else {
        terminal_shows(window, session, tail)
    }
}

fn vscode_shows(window: &Value, session: &Session, title: &str, home: &str) -> bool {
    if !is_vscode(window) || remote_host(window_title(window)) != session.host {
        return false;
    }
    let (folder, tab) = folder_and_tab(window_title(window));
    folders(&session.cwd, home).contains(&folder) && same_tab(&tab, title)
}

fn terminal_shows(window: &Value, session: &Session, tail: &Tail) -> bool {
    let front_tab = window_title(window);
    let name = if tail.named {
        &tail.title
    } else {
        UNNAMED_TERMINAL_CHAT
    };
    (front_tab == name || without_mark(front_tab) == name)
        && session.host.is_empty()
        && is_process_of(window, &ancestors(i64::from(session.pid)))
}

fn runs_in_its_terminal(vscode: &Value, session: &Session, home: &str) -> bool {
    is_vscode(vscode)
        && !session.in_vscode()
        && !session.started_from_afar()
        && session.host.is_empty()
        && folders(&session.cwd, home).contains(&folder_and_tab(window_title(vscode)).0)
        && is_process_of(vscode, &ancestors(i64::from(session.pid)))
}

pub(super) fn without_mark(title: &str) -> &str {
    match title.split_once(' ') {
        Some((mark, name)) if !mark.contains(char::is_alphanumeric) => name,
        _ => title,
    }
}

#[must_use]
pub(super) fn window_for(
    session: &Session,
    title: &str,
    clients: &Value,
    home: &str,
) -> Option<Window> {
    let windows = clients.as_array()?;
    if session.started_from_afar() {
        None
    } else if session.in_vscode() {
        vscode_window(session, title, windows, home)
    } else {
        terminal_window(session, title, windows)
    }
}

fn running_version(window_pid: i64) -> Option<String> {
    let exe = fs::read_link(format!("/proc/{window_pid}/exe")).ok()?;
    let exe = exe.to_string_lossy();
    let exe = PathBuf::from(exe.strip_suffix(" (deleted)").unwrap_or(&exe));
    let product = fs::read(exe.parent()?.join(PRODUCT_JSON)).ok()?;
    let product: Value = serde_json::from_slice(&product).ok()?;
    Some(product.get("version")?.as_str()?.to_string())
}

#[must_use]
pub(super) fn link_reaches(window: &Window, runtime_dir: &Path) -> bool {
    let Some(version) = running_version(window.pid) else {
        return true;
    };
    let start: String = version.chars().take(VERSION_PREFIX_CHARS).collect();
    let tail = format!("-{start}-main.sock");
    let Ok(entries) = fs::read_dir(runtime_dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let name = entry.file_name().to_string_lossy().into_owned();
        name.starts_with("vscode-") && name.ends_with(&tail)
    })
}

fn hex_digit(nibble: u8) -> char {
    char::from_digit(u32::from(nibble), 16).map_or('0', |digit| digit.to_ascii_uppercase())
}

#[must_use]
pub(super) fn open_link(session_id: &str) -> String {
    let mut link = String::from(OPEN_LINK);
    for byte in session_id.bytes() {
        if byte.is_ascii_alphanumeric() || b"_.-~/".contains(&byte) {
            link.push(char::from(byte));
        } else {
            link.push('%');
            link.push(hex_digit(byte >> 4));
            link.push(hex_digit(byte & 0xf));
        }
    }
    link
}

#[cfg(test)]
mod tests {
    use std::process;

    use serde_json::json;

    use super::*;

    #[test]
    fn titles_read_both_vscode_forms() {
        assert_eq!(
            folder_and_tab("stow · panel.py"),
            ("stow".into(), "panel.py".into())
        );
        assert_eq!(
            folder_and_tab("panel.py - stow - Visual Studio Code"),
            ("stow".into(), "panel.py".into())
        );
        assert_eq!(
            remote_host("crossfield [SSH: devbox] · README.md"),
            "devbox"
        );
        assert_eq!(remote_host("stow · a"), "");
    }

    #[test]
    fn a_cut_tab_matches_the_start_of_the_title() {
        assert!(same_tab("Fix the login t…", "Fix the login test"));
        assert!(!same_tab("…", "x"));
        assert!(same_tab("a  b", "a b"));
        assert!(!same_tab("", ""));
    }

    #[test]
    fn folders_run_deepest_first_and_stop_at_home() {
        assert_eq!(folders("/home/me/a/b/", "/home/me"), ["b", "a"]);
        assert_eq!(folders("/", "/home/me"), Vec::<String>::new());
    }

    fn chat(id: &str, entrypoint: &str) -> Session {
        Session::parse(&json!({
            "pid": process::id(),
            "sessionId": id,
            "cwd": "/home/me/proj",
            "entrypoint": entrypoint,
        }))
        .expect("a session file with a pid")
    }

    fn front(chats: &[(Session, &str)], active: &Value) -> Option<String> {
        let list: Vec<Session> = chats.iter().map(|(session, _)| session.clone()).collect();
        let tails = chats
            .iter()
            .map(|(session, name)| {
                let title = if name.is_empty() { "proj" } else { *name };
                let tail = Tail {
                    title: title.to_string(),
                    named: !name.is_empty(),
                    ..Tail::default()
                };
                (session.id.clone(), tail)
            })
            .collect();
        in_front(&list, &tails, active, "/home/me").map(|session| session.id.clone())
    }

    fn vscode(title: &str) -> Value {
        json!({"window": "0xa", "class": "code", "title": title, "pid": 1})
    }

    fn terminal(title: &str, pid: u32) -> Value {
        json!({"window": "0xb", "class": "com.mitchellh.ghostty", "title": title, "pid": pid})
    }

    #[test]
    fn a_vscode_chat_is_in_front_when_its_tab_is_the_active_one() {
        let chats = [
            (chat("login", "claude-vscode"), "Fix the login test today"),
            (chat("docs", "claude-vscode"), "Write the docs"),
        ];
        let shown = front(&chats, &vscode("proj · Fix the login…"));
        assert_eq!(shown.as_deref(), Some("login"));
        assert_eq!(front(&chats, &vscode("proj · main.rs")), None);
        assert_eq!(front(&chats, &vscode("other · Write the docs")), None);
        assert_eq!(front(&chats, &Value::Null), None);
    }

    #[test]
    fn a_cut_tab_that_fits_two_chats_shows_neither() {
        let chats = [
            (chat("a", "claude-vscode"), "Fix the login test today"),
            (chat("b", "claude-vscode"), "Fix the login page"),
        ];
        assert_eq!(front(&chats, &vscode("proj · Fix the login…")), None);
        let whole = front(&chats, &vscode("proj · Fix the login page"));
        assert_eq!(whole.as_deref(), Some("b"));
    }

    #[test]
    fn a_terminal_chat_is_in_front_only_while_its_tab_titles_the_window() {
        let own = process::id();
        let chats = [(chat("a", "cli"), "Fix the login")];
        let shown = front(&chats, &terminal("✳ Fix the login", own));
        assert_eq!(shown.as_deref(), Some("a"));
        assert_eq!(front(&chats, &terminal("~/proj", own)), None);
        assert_eq!(front(&chats, &terminal("~/Fix the login", own)), None);
        assert_eq!(front(&chats, &terminal("✳ Claude Code", own)), None);
        let of_another_process = terminal("✳ Fix the login", u32::MAX);
        assert_eq!(front(&chats, &of_another_process), None);
    }

    #[test]
    fn an_unnamed_terminal_chat_goes_by_claude_codes_own_title() {
        let own = process::id();
        let unnamed = [(chat("a", "cli"), "")];
        for title in ["✳ Claude Code", "⠂ Claude Code", "Claude Code"] {
            let shown = front(&unnamed, &terminal(title, own));
            assert_eq!(shown.as_deref(), Some("a"), "{title}");
        }
        assert_eq!(front(&unnamed, &terminal("~/proj", own)), None);
        let two = [(chat("a", "cli"), ""), (chat("b", "cli"), "")];
        assert_eq!(front(&two, &terminal("✳ Claude Code", own)), None);
    }

    #[test]
    fn a_chat_in_vscodes_terminal_is_in_front_unless_a_chat_tab_is() {
        let window = |tab: &str| {
            json!({"window": "0xa", "class": "code", "title": format!("proj · {tab}"),
                "pid": process::id()})
        };
        let chats = [
            (chat("terminal", "cli"), "Fix the login"),
            (chat("tab", "claude-vscode"), "Write the docs"),
        ];
        let shown = front(&chats, &window("main.rs"));
        assert_eq!(shown.as_deref(), Some("terminal"));
        let shown = front(&chats, &window("Write the docs"));
        assert_eq!(shown.as_deref(), Some("tab"));
        let elsewhere = json!({"window": "0xa", "class": "code", "title": "other · main.rs",
            "pid": process::id()});
        assert_eq!(front(&chats, &elsewhere), None);
    }

    #[test]
    fn a_chat_started_from_afar_is_never_in_front() {
        let chats = [(chat("a", "sdk-cli"), "Fix the login")];
        let active = terminal("✳ Fix the login", process::id());
        assert_eq!(front(&chats, &active), None);
        let active = json!({"window": "0xa", "class": "code", "title": "proj · main.rs",
            "pid": process::id()});
        assert_eq!(front(&chats, &active), None);
    }

    #[test]
    fn the_link_percent_encodes_like_a_url() {
        assert_eq!(open_link("a b/ü"), format!("{OPEN_LINK}a%20b/%C3%BC"));
    }
}
