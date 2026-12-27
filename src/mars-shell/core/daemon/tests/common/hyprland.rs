use std::fs;
use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;

use mars_core_proto::client::CallError;

use super::{LONG_WAIT, eventually};

const SIGNATURE: &str = "SIG";
const ASKS_FOR_PLUGINS: &str = "hl.get_loaded_plugins()";
const PLUGINS: &str = "plugin mars-glass drawing=true";

pub struct Hyprland {
    run: PathBuf,
    asked: Arc<Mutex<Vec<String>>>,
    answer: Arc<Mutex<&'static str>>,
}

impl Hyprland {
    #[must_use]
    pub fn answering_ok(run: &Path) -> Hyprland {
        let folder = run.join("hypr").join(SIGNATURE);
        fs::create_dir_all(&folder).unwrap();
        let requests = UnixListener::bind(folder.join(".socket.sock")).unwrap();
        let asked = Arc::<Mutex<Vec<String>>>::default();
        let heard = Arc::clone(&asked);
        let answer = Arc::new(Mutex::new("ok"));
        let said = Arc::clone(&answer);
        thread::spawn(move || {
            for mut stream in requests.incoming().flatten() {
                let mut buffer = [0u8; 1024];
                let read = stream.read(&mut buffer).unwrap_or(0);
                let request = String::from_utf8_lossy(&buffer[..read]).to_string();
                let answer = if request.contains(ASKS_FOR_PLUGINS) {
                    PLUGINS
                } else {
                    *said.lock().unwrap()
                };
                heard.lock().unwrap().push(request);
                stream.write_all(answer.as_bytes()).ok();
            }
        });
        Hyprland {
            run: run.to_path_buf(),
            asked,
            answer,
        }
    }

    #[must_use]
    pub fn env(&self) -> [(&str, &str); 2] {
        [
            ("XDG_RUNTIME_DIR", self.run.to_str().unwrap()),
            ("HYPRLAND_INSTANCE_SIGNATURE", SIGNATURE),
        ]
    }

    pub fn answers(&self, answer: &'static str) {
        *self.answer.lock().unwrap() = answer;
    }

    #[must_use]
    pub fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }

    #[must_use]
    pub fn heard(&self, times: usize) -> Vec<String> {
        eventually(LONG_WAIT, || self.asked().len() >= times);
        self.asked()
    }
}

pub fn done_or_unheard<T>(answer: Result<T, CallError>) {
    if let Err(error) = answer {
        assert!(error.msg.contains("no answer"), "{error:?}");
    }
}
