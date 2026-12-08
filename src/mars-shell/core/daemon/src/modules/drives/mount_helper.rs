use std::fmt;
use std::path::PathBuf;
use std::process::Stdio;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

use super::address::Address;
use super::{FAILED, TIMEOUT};
use crate::mailbox::{CANCELED, CmdError};
use crate::util::xdg;

const HELPER: &str = "mars/libexec/mars-mount";
const FIELD_GAP: char = '\t';
const FAILURE_CODES: &[&str] = &[CANCELED, "denied", "not_found", "unsupported", TIMEOUT];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Need {
    User,
    Domain,
    Password,
    Anonymous,
    Saving,
}

impl Need {
    fn named(name: &str) -> Option<Need> {
        match name {
            "user" => Some(Need::User),
            "domain" => Some(Need::Domain),
            "password" => Some(Need::Password),
            "anonymous" => Some(Need::Anonymous),
            "saving" => Some(Need::Saving),
            _ => None,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct PasswordAsk {
    pub needs: Vec<Need>,
    pub user: String,
    pub domain: String,
    pub message: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Question {
    pub message: String,
    pub choices: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Said {
    Password(PasswordAsk),
    Question(Question),
    Mounted(String),
    Failed { code: &'static str, message: String },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Keep {
    #[default]
    Never,
    Session,
    Forever,
}

impl Keep {
    fn name(self) -> &'static str {
        match self {
            Keep::Never => "never",
            Keep::Session => "session",
            Keep::Forever => "forever",
        }
    }
}

#[derive(PartialEq, Eq)]
pub(super) struct Login {
    pub user: String,
    pub domain: String,
    pub password: String,
    pub keep: Keep,
}

impl fmt::Debug for Login {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Login")
            .field("user", &self.user)
            .field("domain", &self.domain)
            .field("keep", &self.keep)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Answer {
    Login(Login),
    Anonymous,
    Choice(usize),
    Cancel,
}

fn escaped(text: &str) -> String {
    let mut line = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '\\' => line.push_str("\\\\"),
            '\t' => line.push_str("\\t"),
            '\n' => line.push_str("\\n"),
            other => line.push(other),
        }
    }
    line
}

fn unescaped(field: &str) -> String {
    let mut text = String::with_capacity(field.len());
    let mut characters = field.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            text.push(character);
            continue;
        }
        match characters.next() {
            Some('t') => text.push('\t'),
            Some('n') => text.push('\n'),
            Some(other) => text.push(other),
            None => text.push('\\'),
        }
    }
    text
}

fn line_of(fields: &[&str]) -> String {
    let escaped: Vec<String> = fields.iter().map(|field| escaped(field)).collect();
    format!("{}\n", escaped.join("\t"))
}

impl Answer {
    fn line(&self) -> String {
        match self {
            Answer::Login(login) => line_of(&[
                "login",
                &login.user,
                &login.domain,
                &login.password,
                login.keep.name(),
            ]),
            Answer::Anonymous => line_of(&["anonymous"]),
            Answer::Choice(choice) => line_of(&["choice", &choice.to_string()]),
            Answer::Cancel => line_of(&["cancel"]),
        }
    }
}

fn failure_code(name: &str) -> &'static str {
    FAILURE_CODES
        .iter()
        .find(|known| **known == name)
        .copied()
        .unwrap_or(FAILED)
}

impl Said {
    fn read(line: &str) -> Option<Said> {
        let fields: Vec<String> = line.split(FIELD_GAP).map(unescaped).collect();
        let (kind, rest) = fields.split_first()?;
        match (kind.as_str(), rest) {
            ("password", [needs, user, domain, message]) => Some(Said::Password(PasswordAsk {
                needs: needs.split(',').filter_map(Need::named).collect(),
                user: user.clone(),
                domain: domain.clone(),
                message: message.clone(),
            })),
            ("question", [message, choices @ ..]) => Some(Said::Question(Question {
                message: message.clone(),
                choices: choices.to_vec(),
            })),
            ("mounted", [path]) => Some(Said::Mounted(path.clone())),
            ("failed", [code, message]) => Some(Said::Failed {
                code: failure_code(code),
                message: message.clone(),
            }),
            _ => None,
        }
    }
}

#[must_use]
fn helper() -> PathBuf {
    xdg::data().join(HELPER)
}

fn talk_failed(error: &std::io::Error) -> CmdError {
    CmdError::new(FAILED, format!("talking to mars-mount: {error}"))
}

pub(super) struct MountHelper {
    _child: Child,
    said: Lines<BufReader<ChildStdout>>,
    answers: ChildStdin,
}

impl MountHelper {
    pub(super) async fn start(address: &Address) -> Result<MountHelper, CmdError> {
        let mut child = Command::new(helper())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| CmdError::unavailable(format!("starting mars-mount: {error}")))?;
        let said = child.stdout.take().expect("the helper's stdout is piped");
        let answers = child.stdin.take().expect("the helper's stdin is piped");
        let mut helper = MountHelper {
            _child: child,
            said: BufReader::new(said).lines(),
            answers,
        };
        helper.send(&line_of(&[address.as_str()])).await?;
        Ok(helper)
    }

    async fn send(&mut self, line: &str) -> Result<(), CmdError> {
        self.answers
            .write_all(line.as_bytes())
            .await
            .map_err(|error| talk_failed(&error))
    }

    pub(super) async fn answer(&mut self, answer: &Answer) -> Result<(), CmdError> {
        self.send(&answer.line()).await
    }

    pub(super) async fn next(&mut self) -> Result<Said, CmdError> {
        loop {
            let line = self
                .said
                .next_line()
                .await
                .map_err(|error| talk_failed(&error))?;
            let Some(line) = line else {
                return Err(CmdError::new(
                    FAILED,
                    "mars-mount ended without an answer".into(),
                ));
            };
            if let Some(said) = Said::read(&line) {
                return Ok(said);
            }
            log::warn!("drives: mars-mount said something unknown: {line:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_helper_says() {
        let said = Said::read(
            "password\tuser,password,saving\tme\t\tAuthentication Required\\nEnter password for “me”",
        );
        assert_eq!(
            said,
            Some(Said::Password(PasswordAsk {
                needs: vec![Need::User, Need::Password, Need::Saving],
                user: "me".into(),
                domain: String::new(),
                message: "Authentication Required\nEnter password for “me”".into(),
            }))
        );
        assert_eq!(
            Said::read("question\tIdentity Verification Failed\tLog In Anyway\tCancel Login"),
            Some(Said::Question(Question {
                message: "Identity Verification Failed".into(),
                choices: vec!["Log In Anyway".into(), "Cancel Login".into()],
            }))
        );
        assert_eq!(
            Said::read("mounted\t/run/user/1/gvfs/sftp:host=box/home"),
            Some(Said::Mounted("/run/user/1/gvfs/sftp:host=box/home".into()))
        );
        assert_eq!(Said::read("mounted"), None);
        assert_eq!(Said::read("hello\tthere"), None);
    }

    #[test]
    fn a_password_with_tabs_and_backslashes_reaches_the_helper_whole() {
        let password = "a\tb\\n\nc";
        let line = Answer::Login(Login {
            user: "me".into(),
            domain: String::new(),
            password: password.into(),
            keep: Keep::Session,
        })
        .line();
        assert_eq!(line.matches('\n').count(), 1);
        let fields: Vec<String> = line
            .trim_end_matches('\n')
            .split('\t')
            .map(unescaped)
            .collect();
        assert_eq!(fields, ["login", "me", "", password, "session"]);
    }
}
