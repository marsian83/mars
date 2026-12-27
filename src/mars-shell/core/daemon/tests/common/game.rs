use std::env;
use std::fs;
use std::io::Read;
use std::io::Write;
use std::os::unix::net::UnixListener;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;
use serde_json::json;

use super::Core;
use super::eventually;
use super::remove_dir_if_present;

const SIGNATURE: &str = "DESK";
const ABOUT_SHARES: &str = "mars_capture";
const EVENT_POLL: Duration = Duration::from_millis(10);
const HYPR_LISTENS_WITHIN: Duration = Duration::from_secs(3);

struct Shares {
    listed: String,
    said_from: Instant,
}

pub struct Desk {
    pub root: PathBuf,
    window: Arc<Mutex<Value>>,
    shares: Arc<Mutex<Shares>>,
    events: mpsc::Sender<String>,
    hypr_listens: Arc<AtomicBool>,
}

#[must_use]
pub fn a_game(title: &str) -> Value {
    json!({"address": "0xa1", "class": "steam_app_70", "title": title, "pid": 4242, "fullscreen": 2})
}

#[must_use]
pub fn another_window() -> Value {
    json!({"address": "0xb2", "class": "zen", "title": "A page", "pid": 4243, "fullscreen": 0})
}

impl Desk {
    #[must_use]
    pub fn new(name: &str) -> Desk {
        let root = env::temp_dir().join(format!("mars-core-desk-{}-{name}", process::id()));
        remove_dir_if_present(&root);
        let hypr = root.join("run/hypr").join(SIGNATURE);
        fs::create_dir_all(&hypr).unwrap();
        let window = Arc::new(Mutex::new(json!({})));
        let asked = UnixListener::bind(hypr.join(".socket.sock")).unwrap();
        let answers = Arc::clone(&window);
        let shares = Arc::new(Mutex::new(Shares {
            listed: "[]".into(),
            said_from: Instant::now(),
        }));
        let shared = Arc::clone(&shares);
        thread::spawn(move || {
            for mut stream in asked.incoming().flatten() {
                let mut buffer = [0u8; 256];
                let read = stream.read(&mut buffer).unwrap_or(0);
                let answer = match String::from_utf8_lossy(&buffer[..read]).as_ref() {
                    "j/activewindow" => answers.lock().unwrap().to_string(),
                    asked if asked.contains(ABOUT_SHARES) => {
                        let shares = shared.lock().unwrap();
                        thread::sleep(shares.said_from.saturating_duration_since(Instant::now()));
                        shares.listed.clone()
                    }
                    _ => "[]".to_string(),
                };
                stream.write_all(answer.as_bytes()).ok();
            }
        });
        let listening = UnixListener::bind(hypr.join(".socket2.sock")).unwrap();
        listening.set_nonblocking(true).unwrap();
        let (events, sent) = mpsc::channel::<String>();
        let hypr_listens = Arc::new(AtomicBool::new(false));
        let heard = Arc::clone(&hypr_listens);
        thread::spawn(move || {
            let mut listener: Option<UnixStream> = None;
            loop {
                if let Ok((stream, _)) = listening.accept() {
                    listener = Some(stream);
                    heard.store(true, Ordering::SeqCst);
                }
                match sent.recv_timeout(EVENT_POLL) {
                    Ok(event) => {
                        if let Some(stream) = listener.as_mut() {
                            stream.write_all(event.as_bytes()).ok();
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
        });
        Desk {
            root,
            window,
            shares,
            events,
            hypr_listens,
        }
    }

    #[must_use]
    pub fn core(&self, modules: &str, extra: &[&str], more: &[(&str, &str)]) -> Core {
        let mut args = vec!["--modules", modules];
        args.extend_from_slice(extra);
        let run = self.root.join("run");
        let config = self.root.join("config");
        let no_system_bus = format!("unix:path={}", self.root.join("no-system-bus").display());
        let mut variables = vec![
            ("XDG_RUNTIME_DIR", run.to_str().unwrap()),
            ("XDG_CONFIG_HOME", config.to_str().unwrap()),
            ("HYPRLAND_INSTANCE_SIGNATURE", SIGNATURE),
            ("DBUS_SYSTEM_BUS_ADDRESS", no_system_bus.as_str()),
        ];
        variables.extend_from_slice(more);
        Core::start_with(&args, &variables)
    }

    pub fn focus(&self, window: Value) {
        *self.window.lock().unwrap() = window;
        self.hypr_says("activewindow>>class,title");
    }

    pub fn lists_shares(&self, listed: &str, said_after: Duration) {
        *self.shares.lock().unwrap() = Shares {
            listed: listed.into(),
            said_from: Instant::now() + said_after,
        };
    }

    pub fn hypr_says(&self, event: &str) {
        eventually(HYPR_LISTENS_WITHIN, || {
            self.hypr_listens.load(Ordering::SeqCst)
        });
        self.events.send(format!("{event}\n")).unwrap();
    }

    #[must_use]
    pub fn settings(&self) -> String {
        fs::read_to_string(self.root.join("config/mars/settings.toml")).unwrap_or_default()
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        remove_dir_if_present(&self.root);
    }
}
