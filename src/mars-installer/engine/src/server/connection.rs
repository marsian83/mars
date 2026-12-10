use std::sync::Arc;
use std::time::Duration;

use mars_install_proto::ClientMsg;
use mars_install_proto::MAX_REQUEST_BYTES;
use serde::Deserialize;
use tokio::io::AsyncWriteExt;
use tokio::net::UnixStream;
use tokio::net::unix::OwnedWriteHalf;
use tokio::sync::mpsc;
use tokio::sync::mpsc::Sender;
use tokio::time;

use super::line::LineReader;
use crate::state::ConnId;
use crate::state::Inbound;

const OUTBOX_LINES: usize = 1024;
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Deserialize)]
struct IdOnly {
    id: u64,
}

enum Heard {
    Request(Inbound),
    Nothing,
    Hangup,
}

pub(super) async fn run_connection(stream: UnixStream, conn: ConnId, inbound: Sender<Inbound>) {
    let (reader, mut writer) = stream.into_split();
    let (outbox, mut lines) = mpsc::channel(OUTBOX_LINES);
    if inbound
        .send(Inbound::Joined { conn, outbox })
        .await
        .is_err()
    {
        return;
    }
    let mut requests = LineReader::new(reader, MAX_REQUEST_BYTES);
    loop {
        tokio::select! {
            read = requests.next_line() => {
                let heard = match read {
                    Ok(Some(line)) => heard(conn, line),
                    Ok(None) | Err(_) => Heard::Hangup,
                };
                match heard {
                    Heard::Request(request) => {
                        if inbound.send(request).await.is_err() {
                            break;
                        }
                    }
                    Heard::Nothing => {}
                    Heard::Hangup => break,
                }
            }
            next = lines.recv() => {
                let Some(text) = next else {
                    break;
                };
                if !wrote_line(&mut writer, &text).await {
                    break;
                }
            }
        }
    }
    inbound.send(Inbound::Left { conn }).await.ok();
}

fn heard(conn: ConnId, line: &[u8]) -> Heard {
    if line.iter().all(u8::is_ascii_whitespace) {
        return Heard::Nothing;
    }
    if let Ok(msg) = serde_json::from_slice::<ClientMsg>(line) {
        return Heard::Request(Inbound::Message { conn, msg });
    }
    match serde_json::from_slice::<IdOnly>(line) {
        Ok(IdOnly { id }) => Heard::Request(Inbound::Unreadable { conn, id }),
        Err(_) => Heard::Hangup,
    }
}

async fn wrote_line(writer: &mut OwnedWriteHalf, text: &Arc<str>) -> bool {
    let write = async {
        writer.write_all(text.as_bytes()).await?;
        writer.write_all(b"\n").await
    };
    matches!(time::timeout(WRITE_TIMEOUT, write).await, Ok(Ok(())))
}
