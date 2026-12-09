use std::io;
use std::process::{ExitStatus, Stdio};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader, Lines};
use tokio::process::{Child, ChildStderr};

use super::gh;

const CODE_LINE: &str = "one-time code";
const COPIED: &str = "copied to clipboard";
const CODE_LENGTH: usize = 9;
const CODE_DASH_AT: usize = 4;
const WEB: &str = "https://";
const URL_HOST_ENDS: [char; 3] = ['/', '?', '#'];
const TOKENS: [&str; 2] = ["GH_TOKEN", "GITHUB_TOKEN"];
const URL_ENDINGS: [char; 4] = ['.', ',', ')', '"'];
const RAN_OUT_WORDS: [&str; 2] = ["timed out", "expired"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Failure {
    CodeRanOut,
    Other,
}

impl Failure {
    #[must_use]
    pub(super) fn words(self) -> &'static str {
        match self {
            Failure::CodeRanOut => "The code ran out. Try again.",
            Failure::Other => "Couldn't sign in to GitHub.",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Heard {
    Said,
    Ended(Ending),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ending {
    SignedIn,
    Failed(Failure),
}

#[derive(Debug, Default)]
struct Prompt {
    code: Option<String>,
    url: Option<String>,
    copied: bool,
    code_ran_out: bool,
}

impl Prompt {
    fn hear(&mut self, line: &str) {
        if self.code.is_none() {
            self.code = code_in(line).map(String::from);
            self.copied = self.code.is_some() && line.to_lowercase().contains(COPIED);
        } else if self.url.is_none() {
            self.url = github_url_in(line).map(String::from);
        }
        self.code_ran_out |= says_the_code_ran_out(line);
    }

    #[must_use]
    fn url_once_shown(&self) -> Option<&str> {
        self.url.as_deref()
    }

    #[must_use]
    fn json(&self) -> Value {
        match (&self.code, &self.url) {
            (Some(code), Some(url)) => json!({"code": code, "url": url, "copied": self.copied}),
            _ => json!({}),
        }
    }

    #[must_use]
    fn failure(&self) -> Failure {
        if self.code_ran_out {
            Failure::CodeRanOut
        } else {
            Failure::Other
        }
    }
}

pub(super) struct SignIn {
    child: Child,
    said: Option<Lines<BufReader<ChildStderr>>>,
    prompt: Prompt,
    browser_opened: bool,
}

impl SignIn {
    pub(super) fn start() -> io::Result<SignIn> {
        let mut command = gh::command(&[
            "auth",
            "login",
            "--hostname",
            gh::HOST,
            "--git-protocol",
            "https",
            "--web",
            "--skip-ssh-key",
        ]);
        command.stderr(Stdio::piped());
        for name in TOKENS {
            command.env_remove(name);
        }
        let mut child = command.spawn()?;
        let said = child
            .stderr
            .take()
            .map(|stderr| BufReader::new(stderr).lines());
        Ok(SignIn {
            child,
            said,
            prompt: Prompt::default(),
            browser_opened: false,
        })
    }

    pub(super) async fn heard(&mut self) -> Heard {
        loop {
            let Some(said) = &mut self.said else {
                let exit = self.child.wait().await;
                return Heard::Ended(self.ending(exit));
            };
            tokio::select! {
                biased;
                line = said.next_line() => match line {
                    Ok(Some(line)) => {
                        self.prompt.hear(&line);
                        return Heard::Said;
                    }
                    Ok(None) | Err(_) => self.said = None,
                },
                exit = self.child.wait() => return Heard::Ended(self.ending(exit)),
            }
        }
    }

    pub(super) async fn stop(&mut self) {
        if let Err(error) = self.child.kill().await {
            log::warn!("github: stopping gh auth login: {error}");
        }
    }

    fn ending(&self, exit: io::Result<ExitStatus>) -> Ending {
        match exit {
            Ok(status) if status.success() => Ending::SignedIn,
            Ok(status) => {
                log::info!("github: gh auth login ended with {status}");
                Ending::Failed(self.prompt.failure())
            }
            Err(error) => {
                log::warn!("github: waiting for gh auth login: {error}");
                Ending::Failed(Failure::Other)
            }
        }
    }

    #[must_use]
    pub(super) fn prompt_json(&self) -> Value {
        self.prompt.json()
    }

    #[must_use]
    pub(super) fn url_to_open(&mut self) -> Option<String> {
        if self.browser_opened {
            return None;
        }
        let url = self.prompt.url_once_shown()?.to_string();
        self.browser_opened = true;
        Some(url)
    }
}

#[must_use]
fn code_in(line: &str) -> Option<&str> {
    if !line.to_lowercase().contains(CODE_LINE) {
        return None;
    }
    line.split(|letter: char| !(letter.is_ascii_alphanumeric() || letter == '-'))
        .find(|word| looks_like_a_code(word))
}

fn looks_like_a_code(word: &str) -> bool {
    word.len() == CODE_LENGTH
        && word.char_indices().all(|(at, letter)| {
            if at == CODE_DASH_AT {
                letter == '-'
            } else {
                letter.is_ascii_uppercase() || letter.is_ascii_digit()
            }
        })
}

#[must_use]
fn github_url_in(line: &str) -> Option<&str> {
    let url = line
        .split_whitespace()
        .find(|word| word.starts_with(WEB))?
        .trim_end_matches(URL_ENDINGS);
    let host = url.strip_prefix(WEB)?.split(URL_HOST_ENDS).next()?;
    (host == gh::HOST).then_some(url)
}

#[must_use]
fn says_the_code_ran_out(line: &str) -> bool {
    let line = line.to_lowercase();
    RAN_OUT_WORDS.iter().any(|words| line.contains(words))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE_COPIED: &str = "! One-time code (ABCD-1234) copied to clipboard";
    const OPEN_URL: &str =
        "Open this URL to continue in your web browser: https://github.com/login/device";

    #[test]
    fn the_code_and_url_come_from_what_gh_says() {
        assert_eq!(code_in(CODE_COPIED), Some("ABCD-1234"));
        assert_eq!(
            github_url_in(OPEN_URL),
            Some("https://github.com/login/device")
        );
        assert_eq!(code_in(OPEN_URL), None);
        assert_eq!(github_url_in(CODE_COPIED), None);
    }

    #[test]
    fn an_older_wording_of_the_code_line_is_read_too() {
        assert_eq!(
            code_in("! First copy your one-time code: WXYZ-98AB"),
            Some("WXYZ-98AB")
        );
        assert_eq!(
            github_url_in("Press Enter to open https://github.com/login/device in your browser..."),
            Some("https://github.com/login/device")
        );
    }

    #[test]
    fn only_a_code_gh_copied_is_said_to_be_copied() {
        let mut older = Prompt::default();
        older.hear("! First copy your one-time code: WXYZ-98AB");
        older.hear(OPEN_URL);
        assert_eq!(older.json()["copied"], false);
    }

    #[test]
    fn a_code_shaped_word_outside_the_code_line_is_not_the_code() {
        assert_eq!(code_in("Retrying ABCD-1234 in a moment"), None);
    }

    #[test]
    fn only_a_github_url_after_the_code_is_taken() {
        assert_eq!(
            github_url_in("Open this URL: https://github.com.example.org/login/device"),
            None
        );
        let mut prompt = Prompt::default();
        prompt.hear(OPEN_URL);
        prompt.hear(CODE_COPIED);
        assert_eq!(prompt.url_once_shown(), None);
        prompt.hear("Open this URL: https://example.org/login/device");
        assert_eq!(prompt.url_once_shown(), None);
        prompt.hear(OPEN_URL);
        assert_eq!(
            prompt.url_once_shown(),
            Some("https://github.com/login/device")
        );
    }

    #[test]
    fn the_prompt_is_shown_only_once_both_are_known() {
        let mut prompt = Prompt::default();
        prompt.hear(CODE_COPIED);
        assert_eq!(prompt.json(), json!({}));
        assert_eq!(prompt.url_once_shown(), None);
        prompt.hear(OPEN_URL);
        assert_eq!(
            prompt.json(),
            json!({"code": "ABCD-1234", "url": "https://github.com/login/device", "copied": true})
        );
        assert_eq!(
            prompt.url_once_shown(),
            Some("https://github.com/login/device")
        );
    }

    #[test]
    fn a_login_that_timed_out_says_the_code_ran_out() {
        let mut prompt = Prompt::default();
        prompt.hear(CODE_COPIED);
        assert_eq!(prompt.failure(), Failure::Other);
        prompt.hear("failed to authenticate via web browser: authentication timed out");
        assert_eq!(prompt.failure(), Failure::CodeRanOut);
        assert_eq!(prompt.failure().words(), "The code ran out. Try again.");
    }
}
