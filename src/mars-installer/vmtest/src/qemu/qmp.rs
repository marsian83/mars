use std::path::Path;
use std::thread;
use std::time::Duration;
use std::time::Instant;

use anyhow::Context;
use serde_json::Value;
use serde_json::json;

use crate::line_channel::LineChannel;

const REPLY_WAIT: Duration = Duration::from_mins(1);
const KEY_HOLD: Duration = Duration::from_millis(60);
const KEY_READ_GAP: Duration = Duration::from_millis(60);

pub(crate) struct Qmp {
    channel: LineChannel,
}

impl Qmp {
    pub(crate) fn connect(socket: &Path, limit: Duration) -> anyhow::Result<Self> {
        let mut qmp = Self {
            channel: LineChannel::connect(socket, limit)?,
        };
        qmp.channel
            .next_line(Instant::now() + REPLY_WAIT)?
            .context("QEMU sent no QMP greeting")?;
        qmp.execute("qmp_capabilities", &json!({}))?;
        Ok(qmp)
    }

    pub(crate) fn execute(&mut self, command: &str, arguments: &Value) -> anyhow::Result<Value> {
        let request = json!({"execute": command, "arguments": arguments});
        self.channel.send_line(request.to_string().as_bytes())?;
        let deadline = Instant::now() + REPLY_WAIT;
        loop {
            let line = self
                .channel
                .next_line(deadline)?
                .with_context(|| format!("QEMU didn't answer {command}"))?;
            let mut reply: Value = serde_json::from_slice(&line)
                .with_context(|| format!("reading QEMU's answer to {command}"))?;
            if let Some(error) = reply.get("error") {
                anyhow::bail!("QEMU refused {command}: {error}");
            }
            if let Some(returned) = reply.get_mut("return") {
                return Ok(returned.take());
            }
        }
    }

    pub(crate) fn screendump(&mut self, path: &Path, format: &str) -> anyhow::Result<()> {
        let filename = path.to_str().context("a screenshot path QEMU can take")?;
        self.execute(
            "screendump",
            &json!({"filename": filename, "format": format}),
        )?;
        Ok(())
    }

    pub(crate) fn press(&mut self, chord: &[&str]) -> anyhow::Result<()> {
        let keys: Vec<Value> = chord
            .iter()
            .map(|key| json!({"type": "qcode", "data": key}))
            .collect();
        self.execute(
            "send-key",
            &json!({"keys": keys, "hold-time": KEY_HOLD.as_millis()}),
        )?;
        thread::sleep(KEY_HOLD + KEY_READ_GAP);
        Ok(())
    }
}
