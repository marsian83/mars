use std::io;
use std::io::Read;
use std::io::Write;
use std::os::unix::net::UnixStream as BlockingUnixStream;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::net::UnixStream;
use tokio::sync::Semaphore;

const QUERY_TIMEOUT: Duration = Duration::from_millis(500);
const SET_CURSOR_TIMEOUT: Duration = Duration::from_secs(3);
const RUN_AGAIN_TIMEOUT: Duration = Duration::from_secs(1);
const WAKE_TIMEOUT: Duration = Duration::from_secs(5);
const SCREENS_OFF: &str = r#"hl.dsp.dpms({ action = "off" })"#;
const SCREENS_ON: &str = r#"hl.dsp.dpms({ action = "on" })"#;
const AS_IF_USED: &str = "hl.dsp.force_idle(0)";
const THEN_REDRAW: &str = "r/";
const ANY_QUERY: &str = "splash";
const RAN: &str = "ok";
const RELOAD: &str = "reload";
const RUN_AGAIN_FUNCTION: &str = "mars_run_again";
const QUERY_SOCKET: &str = ".socket.sock";
const EVENT_SOCKET: &str = ".socket2.sock";
const CONNECTIONS_AT_ONCE: usize = 4;
const BATCH: &str = "[[BATCH]]";
const BATCH_ANSWERS_APART: &str = "\n\n\n";

static CONNECTIONS: Semaphore = Semaphore::const_new(CONNECTIONS_AT_ONCE);

pub fn instance_dir() -> io::Result<PathBuf> {
    let signature = std::env::var("HYPRLAND_INSTANCE_SIGNATURE")
        .ok()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "not in Hyprland"))?;
    Ok(mars_core_proto::paths::runtime_dir()
        .join("hypr")
        .join(signature))
}

fn json_request(what: &str) -> String {
    format!("j/{what}")
}

fn parse_answer(what: &str, bytes: &[u8]) -> io::Result<Value> {
    serde_json::from_str(&String::from_utf8_lossy(bytes))
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("j/{what}: {e}")))
}

async fn request(text: &str) -> io::Result<Vec<u8>> {
    request_within(text, QUERY_TIMEOUT).await
}

async fn request_within(text: &str, limit: Duration) -> io::Result<Vec<u8>> {
    let socket = instance_dir()?.join(QUERY_SOCKET);
    let ask = async {
        let _connection = CONNECTIONS.acquire().await.map_err(io::Error::other)?;
        let mut stream = UnixStream::connect(socket).await?;
        stream.write_all(text.as_bytes()).await?;
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).await?;
        Ok::<_, io::Error>(answer)
    };
    tokio::time::timeout(limit, ask)
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, format!("{text}: no answer")))?
}

pub async fn query(what: &str) -> io::Result<Value> {
    query_within(what, QUERY_TIMEOUT).await
}

pub async fn query_within(what: &str, limit: Duration) -> io::Result<Value> {
    let answer = request_within(&json_request(what), limit).await?;
    parse_answer(what, &answer)
}

pub async fn query_each(whats: &[String]) -> io::Result<Vec<Option<Value>>> {
    if whats.is_empty() {
        return Ok(Vec::new());
    }
    let asks: Vec<String> = whats.iter().map(|what| json_request(what)).collect();
    let answer = request(&format!("{BATCH}{}", asks.join(";"))).await?;
    let answers: Vec<Option<Value>> = String::from_utf8_lossy(&answer)
        .split(BATCH_ANSWERS_APART)
        .map(|one| serde_json::from_str(one).ok())
        .collect();
    if answers.len() == whats.len() {
        Ok(answers)
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{} answers to {} asks", answers.len(), whats.len()),
        ))
    }
}

pub async fn lua(verb: LuaVerb, code: &str) -> io::Result<String> {
    let answer = request(&format!("{} {code}", verb.as_str())).await?;
    Ok(String::from_utf8_lossy(&answer).trim().to_string())
}

pub async fn lua_returned(code: &str) -> io::Result<String> {
    lua(LuaVerb::Repl, code).await
}

pub async fn dispatch(code: &str) -> io::Result<String> {
    lua(LuaVerb::Dispatch, code).await
}

pub async fn light_screens() -> io::Result<String> {
    dispatch(SCREENS_ON).await
}

pub async fn wake_screens() -> io::Result<()> {
    request_within(ANY_QUERY, WAKE_TIMEOUT).await?;
    let dispatch = LuaVerb::Dispatch.as_str();
    let asked = format!("{BATCH}{dispatch} {SCREENS_ON};{THEN_REDRAW}{dispatch} {AS_IF_USED}");
    let answer = request_within(&asked, WAKE_TIMEOUT).await?;
    let answer = String::from_utf8_lossy(&answer);
    if answer
        .trim()
        .split(BATCH_ANSWERS_APART)
        .all(|one| one.trim() == RAN)
    {
        Ok(())
    } else {
        Err(io::Error::other(answer.trim().to_string()))
    }
}

pub async fn darken_screens() -> io::Result<String> {
    dispatch(SCREENS_OFF).await
}

pub async fn set_cursor(theme: &str, size: u32) -> io::Result<String> {
    let answer = request_within(&format!("setcursor {theme} {size}"), SET_CURSOR_TIMEOUT).await?;
    Ok(String::from_utf8_lossy(&answer).trim().to_string())
}

pub async fn switch_keyboard_layout(keyboard: &str, index: u64) -> io::Result<()> {
    let answer = request(&format!("switchxkblayout {keyboard} {index}")).await?;
    if answer.trim_ascii() == RAN.as_bytes() {
        Ok(())
    } else {
        Err(io::Error::other(
            String::from_utf8_lossy(&answer).trim().to_string(),
        ))
    }
}

pub async fn eval_within(code: &str, limit: Duration) -> io::Result<String> {
    let answer = request_within(&format!("{} {code}", LuaVerb::Eval.as_str()), limit).await?;
    Ok(String::from_utf8_lossy(&answer).trim().to_string())
}

pub async fn reload() -> io::Result<String> {
    let answer = request(RELOAD).await?;
    Ok(String::from_utf8_lossy(&answer).trim().to_string())
}

pub async fn config_file_runs_again(name: &str) -> io::Result<()> {
    let code = format!("{RUN_AGAIN_FUNCTION}([[{name}]])");
    let answer = eval_within(&code, RUN_AGAIN_TIMEOUT).await?;
    if answer == RAN {
        Ok(())
    } else {
        Err(io::Error::other(answer))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LuaVerb {
    Dispatch,
    Eval,
    Repl,
}

impl LuaVerb {
    fn as_str(self) -> &'static str {
        match self {
            LuaVerb::Dispatch => "dispatch",
            LuaVerb::Eval => "eval",
            LuaVerb::Repl => "repl",
        }
    }
}

pub async fn events() -> io::Result<UnixStream> {
    UnixStream::connect(instance_dir()?.join(EVENT_SOCKET)).await
}

pub fn query_blocking(what: &str) -> io::Result<Value> {
    let mut stream = BlockingUnixStream::connect(instance_dir()?.join(QUERY_SOCKET))?;
    stream.set_read_timeout(Some(QUERY_TIMEOUT))?;
    stream.set_write_timeout(Some(QUERY_TIMEOUT))?;
    stream.write_all(json_request(what).as_bytes())?;
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer)?;
    parse_answer(what, &answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_title_that_is_not_utf8_keeps_the_answer() {
        let answer = b"[{\"address\": \"0x1\", \"title\": \"Caf\xe9\"}]";
        let clients = parse_answer("clients", answer).unwrap();
        assert_eq!(clients[0]["address"], "0x1");
        assert_eq!(clients[0]["title"], "Caf\u{fffd}");
    }
}
