use std::path::Path;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use mars_ext::util::lines::read_line;
use mars_ext::util::send_if_listening;
use tokio::io::AsyncReadExt;
use tokio::io::BufReader;
use tokio::process::Command;
use tokio::sync::mpsc::UnboundedSender;

use super::files::TRANSCRIPT_TAIL_BYTES;

const SCRIPT: &str = include_str!("remote_script.sh");
const RETRY_AFTER: [Duration; 5] = [
    Duration::from_secs(10),
    Duration::from_secs(30),
    Duration::from_mins(1),
    Duration::from_mins(2),
    Duration::from_mins(5),
];
const CONNECT_TIMEOUT_S: &str = "15";
const KEEPALIVE_INTERVAL_S: &str = "30";
const KEEPALIVE_MISSES: &str = "3";
const NO_CONFIG: &str = "none";
const STDERR_BYTES: u64 = 4096;
const FILE_ROW: &[u8] = b"S";
const LIST_START: &[u8] = b"L";
const TAIL_START: &[u8] = b"T ";
const BLOCK_END: &[u8] = b".";

#[derive(Debug, PartialEq, Eq)]
pub(super) struct RemoteFile {
    pub pid: i32,
    pub start: String,
    pub body: String,
}

#[derive(Debug)]
pub(super) enum Message {
    Files {
        host: String,
        files: Vec<RemoteFile>,
    },
    Tail {
        host: String,
        id: String,
        lines: Vec<u8>,
    },
    Ended {
        host: String,
    },
}

enum Block {
    Files,
    Tail(String),
}

enum Parsed {
    Files(Vec<RemoteFile>),
    Tail { id: String, lines: Vec<u8> },
}

#[derive(Default)]
struct Parser {
    open: Option<(Block, Vec<Vec<u8>>)>,
}

impl Parser {
    fn take(&mut self, line: &[u8]) -> Option<Parsed> {
        let Some((_, rows)) = &mut self.open else {
            self.open = open_block(line).map(|block| (block, Vec::new()));
            return None;
        };
        if line != BLOCK_END {
            rows.push(line.to_vec());
            return None;
        }
        let (block, rows) = self.open.take()?;
        Some(match block {
            Block::Files => Parsed::Files(rows.iter().filter_map(|row| file_of(row)).collect()),
            Block::Tail(id) => Parsed::Tail {
                id,
                lines: rows.join(&b'\n'),
            },
        })
    }
}

fn open_block(line: &[u8]) -> Option<Block> {
    if line == LIST_START {
        return Some(Block::Files);
    }
    let id = line.strip_prefix(TAIL_START)?;
    Some(Block::Tail(String::from_utf8_lossy(id).into_owned()))
}

fn file_of(row: &[u8]) -> Option<RemoteFile> {
    let mut parts = row.splitn(4, |&byte| byte == b' ');
    let (mark, pid, start, body) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    if mark != FILE_ROW || pid.is_empty() || !pid.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let start = String::from_utf8_lossy(start);
    Some(RemoteFile {
        pid: String::from_utf8_lossy(pid).parse().ok()?,
        start: if start == "-" {
            String::new()
        } else {
            start.into_owned()
        },
        body: String::from_utf8_lossy(body).into_owned(),
    })
}

fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r#"'"'"'"#))
}

fn config_or_none(user_config: &Path) -> &Path {
    if user_config.exists() {
        user_config
    } else {
        Path::new(NO_CONFIG)
    }
}

fn command(host: &str, config: &Path) -> Command {
    let script = SCRIPT.replace("TAIL", &TRANSCRIPT_TAIL_BYTES.to_string());
    let mut ssh = Command::new("ssh");
    ssh.args(["-T", "-F"])
        .arg(config)
        .args(["-o", "BatchMode=yes"])
        .args(["-o", &format!("ConnectTimeout={CONNECT_TIMEOUT_S}")])
        .args(["-o", &format!("ServerAliveInterval={KEEPALIVE_INTERVAL_S}")])
        .args(["-o", &format!("ServerAliveCountMax={KEEPALIVE_MISSES}")])
        .arg(host)
        .arg(format!("bash -c {}", quoted(&script)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    ssh
}

fn retry_after(failures: usize) -> Duration {
    match failures {
        0 => RETRY_AFTER[0],
        _ => RETRY_AFTER[failures.min(RETRY_AFTER.len() - 1)],
    }
}

pub(super) async fn keep_link(
    host: String,
    user_config: PathBuf,
    messages: UnboundedSender<Message>,
) {
    let mut failures = 0;
    loop {
        let got_any = run_once(&host, &user_config, &messages).await;
        send_if_listening(&messages, Message::Ended { host: host.clone() });
        failures = if got_any { 0 } else { failures + 1 };
        tokio::time::sleep(retry_after(failures)).await;
    }
}

async fn run_once(host: &str, user_config: &Path, messages: &UnboundedSender<Message>) -> bool {
    let mut child = match command(host, config_or_none(user_config)).spawn() {
        Ok(child) => child,
        Err(error) => {
            log::warn!("claude: {host}: {error}");
            return false;
        }
    };
    let (Some(_stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        return false;
    };
    let mut reader = BufReader::new(stdout);
    let (mut parser, mut line, mut got_any) = (Parser::default(), Vec::new(), false);
    while matches!(read_line(&mut reader, &mut line).await, Ok(true)) {
        got_any = true;
        let parsed = parser.take(&line);
        line.clear();
        if let Some(message) = message_of(host, parsed) {
            send_if_listening(messages, message);
        }
    }
    child.wait().await.ok();
    if !got_any {
        log_why_silent(host, stderr).await;
    }
    got_any
}

fn message_of(host: &str, parsed: Option<Parsed>) -> Option<Message> {
    let host = host.to_string();
    Some(match parsed? {
        Parsed::Files(files) => Message::Files { host, files },
        Parsed::Tail { id, lines } => Message::Tail { host, id, lines },
    })
}

async fn log_why_silent(host: &str, stderr: tokio::process::ChildStderr) {
    let mut text = Vec::new();
    stderr.take(STDERR_BYTES).read_to_end(&mut text).await.ok();
    let text = String::from_utf8_lossy(&text);
    if let Some(last) = text.trim().lines().last() {
        log::warn!("claude: {host}: {last}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(parser: &mut Parser, lines: &[&str]) -> Vec<Parsed> {
        lines
            .iter()
            .filter_map(|line| parser.take(line.as_bytes()))
            .collect()
    }

    #[test]
    fn a_list_block_gives_each_session_file() {
        let mut parser = Parser::default();
        let parsed = feed(
            &mut parser,
            &[
                "noise",
                "L",
                r#"S 12 345 {"a": 1}"#,
                "S 13 - {}",
                "S x 1 {}",
                "S 14 5",
                ".",
            ],
        );
        let [Parsed::Files(files)] = parsed.as_slice() else {
            panic!("one list expected");
        };
        assert_eq!(
            *files,
            [
                RemoteFile {
                    pid: 12,
                    start: "345".into(),
                    body: r#"{"a": 1}"#.into()
                },
                RemoteFile {
                    pid: 13,
                    start: String::new(),
                    body: "{}".into()
                },
            ]
        );
    }

    #[test]
    fn a_tail_block_joins_its_lines_and_may_be_empty() {
        let mut parser = Parser::default();
        let parsed = feed(&mut parser, &["T abc", "one", "two", ".", "T def", "."]);
        let [
            Parsed::Tail { id, lines },
            Parsed::Tail {
                id: second,
                lines: none,
            },
        ] = parsed.as_slice()
        else {
            panic!("two tails expected");
        };
        assert_eq!(
            (id.as_str(), lines.as_slice()),
            ("abc", b"one\ntwo".as_slice())
        );
        assert_eq!((second.as_str(), none.as_slice()), ("def", b"".as_slice()));
    }

    #[test]
    fn retries_start_at_ten_seconds_and_stop_growing_at_five_minutes() {
        let seconds: Vec<u64> = (0..7).map(|n| retry_after(n).as_secs()).collect();
        assert_eq!(seconds, [10, 30, 60, 120, 300, 300, 300]);
    }

    #[test]
    fn without_a_config_of_your_own_ssh_reads_none() {
        let missing = Path::new("/nonexistent/.ssh/config");
        assert_eq!(config_or_none(missing), Path::new("none"));
    }

    #[test]
    fn the_script_is_quoted_for_a_remote_shell() {
        assert_eq!(quoted("a'b $c"), r#"'a'"'"'b $c'"#);
    }
}
