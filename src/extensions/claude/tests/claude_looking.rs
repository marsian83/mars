#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::fs;
use std::process;
use std::process::Child;
use std::process::Command;
use std::time::Duration;

use common::FakeCore;
use common::now_ms;
use common::places;
use common::proc_start;
use mars_ext_claude::Places;
use serde_json::Value;
use serde_json::json;

const CHAT: &str = "s-1";
const TITLE: &str = "Fix the login test";
const DONE_AGO_MS: i64 = 60_000;
const TOO_SHORT_A_LOOK: Duration = Duration::from_millis(500);
const LONG_ENOUGH_A_LOOK: Duration = Duration::from_millis(1500);
const SETTLED: Duration = Duration::from_millis(300);

struct Chat {
    places: Places,
    process: Child,
    entrypoint: &'static str,
}

impl Chat {
    fn new(name: &str, entrypoint: &'static str) -> Chat {
        let places = places(name);
        let chat = Chat {
            places,
            process: Command::new("sleep").arg("60").spawn().unwrap(),
            entrypoint,
        };
        chat.named(TITLE);
        chat
    }

    fn named(&self, title: &str) {
        let folder = (self.places.claude_config).join("projects/-home-someone-proj");
        fs::create_dir_all(&folder).unwrap();
        let line = json!({"type": "ai-title", "aiTitle": title});
        fs::write(folder.join(format!("{CHAT}.jsonl")), format!("{line}\n")).unwrap();
    }

    fn becomes(&self, status: &str, at: i64) {
        let pid = self.process.id();
        let file = json!({"pid": pid, "sessionId": CHAT, "cwd": "/home/someone/proj",
            "startedAt": 1_700_000_000_000_i64, "procStart": proc_start(pid),
            "kind": "interactive", "entrypoint": self.entrypoint, "status": status,
            "statusUpdatedAt": at});
        let sessions = self.places.claude_config.join("sessions");
        let partial = sessions.join(".tmp");
        fs::write(&partial, file.to_string()).unwrap();
        fs::rename(&partial, sessions.join(format!("{pid}.json"))).unwrap();
    }

    fn seen_at(&self) -> Option<f64> {
        let text = fs::read_to_string(self.places.state.join("claude-seen.json")).ok()?;
        let seen: Value = serde_json::from_str(&text).ok()?;
        seen[CHAT].as_f64()
    }

    async fn served<F: Future<Output = ()>>(&self, script: impl FnOnce(FakeCore) -> F) {
        common::served(&self.places, script).await;
    }
}

impl Drop for Chat {
    fn drop(&mut self) {
        self.process.kill().ok();
        self.process.wait().ok();
        fs::remove_dir_all(self.places.claude_config.parent().unwrap()).ok();
    }
}

fn vscode(tab: &str) -> Value {
    json!({"window": "0xa1", "class": "code", "title": format!("proj · {tab}"), "pid": 1,
        "fullscreen": 0})
}

fn terminal(tab: &str) -> Value {
    json!({"window": "0xb1", "class": "com.mitchellh.ghostty", "title": tab,
        "pid": process::id(), "fullscreen": 0})
}

fn fullscreen_film() -> Value {
    json!({"window": "0xc1", "class": "mpv", "title": "A film", "pid": 1, "fullscreen": 2})
}

fn status(core: &FakeCore) -> &str {
    core.row(CHAT)
        .and_then(|row| row["status"].as_str())
        .unwrap_or_default()
}

fn unseen(core: &FakeCore) -> bool {
    core.row(CHAT).is_some_and(|row| row["unseen"] == true)
}

fn card(core: &FakeCore) -> Vec<&str> {
    core.published("popup")
        .and_then(|popup| popup["rows"].as_array())
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

#[tokio::test]
async fn a_finished_chat_in_front_for_a_second_is_read() {
    let chat = &Chat::new("looking-read", "claude-vscode");
    let done_at = now_ms() - DONE_AGO_MS;
    chat.becomes("idle", done_at);
    chat.served(|mut core| async move {
        core.connected(json!([])).await;
        core.until("the chat unseen", unseen).await;
        core.topic("hypr.active", vscode("Fix the login…")).await;
        core.heard_for(TOO_SHORT_A_LOOK).await;
        assert!(unseen(&core), "a glance doesn't read it");
        core.until("the chat read", |core| !unseen(core)).await;
    })
    .await;
    assert_eq!(chat.seen_at(), Some(done_at as f64 / 1000.0));
}

#[tokio::test]
async fn a_chat_finishing_in_front_is_never_unseen() {
    let chat = &Chat::new("looking-finish", "claude-vscode");
    let started = now_ms();
    chat.becomes("busy", started);
    chat.served(|mut core| async move {
        core.connected(json!([])).await;
        core.until("the chat at work", |core| status(core) == "busy")
            .await;
        core.topic("hypr.active", vscode(TITLE)).await;
        core.heard_for(LONG_ENOUGH_A_LOOK).await;
        chat.becomes("idle", started + 5000);
        core.until("the chat finished", |core| status(core) == "idle")
            .await;
        assert!(!unseen(&core));
        core.heard_for(SETTLED).await;
        assert!(!unseen(&core));
        assert_eq!(core.published("summary").unwrap()["asked"], 0);
    })
    .await;
}

#[tokio::test]
async fn a_chat_named_anew_while_in_front_stays_in_front() {
    let chat = &Chat::new("looking-named", "claude-vscode");
    let started = now_ms();
    chat.becomes("busy", started);
    chat.served(|mut core| async move {
        core.connected(json!([])).await;
        core.until("the chat at work", |core| status(core) == "busy")
            .await;
        core.topic("hypr.active", vscode(TITLE)).await;
        core.heard_for(LONG_ENOUGH_A_LOOK).await;
        chat.named("Repair the sign-in");
        core.topic("hypr.active", vscode("Repair the sign-in"))
            .await;
        core.heard_for(LONG_ENOUGH_A_LOOK + SETTLED).await;
        chat.becomes("idle", started + 5000);
        core.until("the chat finished", |core| status(core) == "idle")
            .await;
        assert!(!unseen(&core));
        assert_eq!(core.published("summary").unwrap()["asked"], 0);
    })
    .await;
}

#[tokio::test]
async fn a_chat_named_after_it_finished_is_still_known_by_its_tab() {
    let chat = &Chat::new("looking-late-name", "claude-vscode");
    chat.becomes("idle", now_ms() - DONE_AGO_MS);
    chat.served(|mut core| async move {
        core.connected(json!([])).await;
        core.until("the chat unseen", unseen).await;
        chat.named("Repair the sign-in");
        core.topic("hypr.active", vscode("Repair the sign-in"))
            .await;
        core.until("the chat read", |core| !unseen(core)).await;
    })
    .await;
}

#[tokio::test]
async fn an_ask_looked_at_leaves_the_card_for_good() {
    let chat = &Chat::new("looking-ask", "claude-vscode");
    let started = now_ms();
    chat.becomes("busy", started);
    chat.served(|mut core| async move {
        core.connected(json!([])).await;
        core.until("the chat at work", |core| status(core) == "busy")
            .await;
        chat.becomes("waiting", started + 5000);
        core.until("the ask on the card", |core| card(core) == [CHAT])
            .await;
        core.topic("hypr.active", vscode(TITLE)).await;
        core.until("the ask off the card", |core| card(core).is_empty())
            .await;
        core.topic("hypr.active", vscode("main.rs")).await;
        core.heard_for(SETTLED).await;
        assert!(card(&core).is_empty());
    })
    .await;
}

#[tokio::test]
async fn an_ask_over_fullscreen_comes_up_after_it() {
    let chat = &Chat::new("looking-fullscreen", "claude-vscode");
    let started = now_ms();
    chat.becomes("busy", started);
    chat.served(|mut core| async move {
        core.connected(json!([])).await;
        core.topic("hypr.active", fullscreen_film()).await;
        core.until("the chat at work", |core| status(core) == "busy")
            .await;
        chat.becomes("waiting", started + 5000);
        core.until("the chat asking", |core| status(core) == "waiting")
            .await;
        core.heard_for(SETTLED).await;
        assert!(card(&core).is_empty());
        core.topic("hypr.active", vscode("main.rs")).await;
        core.until("the ask on the card", |core| card(core) == [CHAT])
            .await;
    })
    .await;
}

#[tokio::test]
async fn an_ask_in_a_background_terminal_tab_comes_up_until_its_tab_is_looked_at() {
    let chat = &Chat::new("looking-tab", "cli");
    let started = now_ms();
    chat.becomes("busy", started);
    chat.served(|mut core| async move {
        core.connected(json!([])).await;
        core.topic("hypr.active", terminal("~/proj")).await;
        core.until("the chat at work", |core| status(core) == "busy")
            .await;
        chat.becomes("waiting", started + 5000);
        core.until("the ask on the card", |core| card(core) == [CHAT])
            .await;
        core.topic("hypr.active", terminal(&format!("✳ {TITLE}")))
            .await;
        core.heard_for(TOO_SHORT_A_LOOK).await;
        assert_eq!(card(&core), [CHAT]);
        core.topic("hypr.active", terminal(&format!("✶ {TITLE}")))
            .await;
        core.until("the ask off the card", |core| card(core).is_empty())
            .await;
    })
    .await;
}

#[tokio::test]
async fn nothing_is_read_while_the_screen_is_locked() {
    let chat = &Chat::new("looking-locked", "claude-vscode");
    let done_at = now_ms() - DONE_AGO_MS;
    chat.becomes("idle", done_at);
    chat.served(|mut core| async move {
        core.connected(json!([])).await;
        core.topic("session", json!({"locked": true})).await;
        core.topic("hypr.active", vscode(TITLE)).await;
        core.until("the chat unseen", unseen).await;
        core.heard_for(LONG_ENOUGH_A_LOOK).await;
        assert!(unseen(&core));
        assert_ne!(chat.seen_at(), Some(done_at as f64 / 1000.0));
        core.topic("session", json!({"locked": false})).await;
        core.until("the chat read once unlocked", |core| !unseen(core))
            .await;
    })
    .await;
}
