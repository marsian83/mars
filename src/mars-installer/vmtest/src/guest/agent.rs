use std::path::Path;
use std::time::Duration;
use std::time::Instant;

use anyhow::Context;
use serde::Deserialize;
use serde::Serialize;

use crate::hex;
use crate::line_channel::LineChannel;

const PING_WAIT: Duration = Duration::from_secs(2);
const REPLY_GRACE: Duration = Duration::from_secs(30);
const STDERR_TAIL_LINES: usize = 12;

pub(crate) struct Agent {
    channel: LineChannel,
    next_id: u64,
}

#[derive(Serialize)]
struct AgentRequest<'script> {
    id: u64,
    script: &'script str,
    stdin: String,
    timeout: u64,
}

#[derive(Deserialize)]
struct AgentReply {
    id: u64,
    exit: Option<i32>,
    stdout: String,
    stderr: String,
}

pub(crate) struct Ran {
    pub(crate) exit: Option<i32>,
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: Vec<u8>,
}

impl Ran {
    pub(crate) fn succeeded(&self) -> bool {
        self.exit == Some(0)
    }

    pub(crate) fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    pub(crate) fn stderr_tail(&self) -> String {
        let text = String::from_utf8_lossy(&self.stderr);
        let lines: Vec<&str> = text.lines().collect();
        lines[lines.len().saturating_sub(STDERR_TAIL_LINES)..].join("\n")
    }
}

impl Agent {
    pub(crate) fn connect(socket: &Path, limit: Duration) -> anyhow::Result<Self> {
        let deadline = Instant::now() + limit;
        let mut agent = Self {
            channel: LineChannel::connect(socket, limit)?,
            next_id: 1,
        };
        while Instant::now() < deadline {
            let id = agent.send("true", &[], PING_WAIT)?;
            if agent.reply(id, Instant::now() + PING_WAIT)?.is_some() {
                return Ok(agent);
            }
        }
        anyhow::bail!("the guest agent didn't answer within {limit:?}")
    }

    pub(crate) fn run(
        &mut self,
        script: &str,
        stdin: &[u8],
        limit: Duration,
    ) -> anyhow::Result<Ran> {
        let id = self.send(script, stdin, limit)?;
        let reply = self
            .reply(id, Instant::now() + limit + REPLY_GRACE)?
            .with_context(|| format!("the guest agent gave no answer within {limit:?}"))?;
        Ok(Ran {
            exit: reply.exit,
            stdout: hex::decode(&reply.stdout)?,
            stderr: hex::decode(&reply.stderr)?,
        })
    }

    pub(crate) fn output(&mut self, script: &str, limit: Duration) -> anyhow::Result<String> {
        let ran = self.run(script, &[], limit)?;
        if !ran.succeeded() {
            anyhow::bail!(
                "`{script}` in the guest ended with {:?}:\n{}",
                ran.exit,
                ran.stderr_tail()
            );
        }
        Ok(ran.stdout_text())
    }

    fn send(&mut self, script: &str, stdin: &[u8], limit: Duration) -> anyhow::Result<u64> {
        let id = self.next_id;
        self.next_id += 1;
        let request = AgentRequest {
            id,
            script,
            stdin: hex::encode(stdin),
            timeout: limit.as_secs().max(1),
        };
        self.channel.send_line(&serde_json::to_vec(&request)?)?;
        Ok(id)
    }

    fn reply(&mut self, id: u64, deadline: Instant) -> anyhow::Result<Option<AgentReply>> {
        while let Some(line) = self.channel.next_line(deadline)? {
            let reply: AgentReply =
                serde_json::from_slice(&line).context("reading the guest agent's reply")?;
            if reply.id == id {
                return Ok(Some(reply));
            }
        }
        Ok(None)
    }
}
