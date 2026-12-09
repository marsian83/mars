use std::future;
use std::pin::Pin;

use serde_json::Value;
use tokio::task::JoinSet;

use crate::mailbox::{CmdError, Reply};

pub(super) type Finish = Pin<Box<dyn Future<Output = Result<Value, CmdError>> + Send>>;

pub(super) struct Capturing {
    pub pid: Option<u32>,
    pub finish: Finish,
}

struct Finished {
    reply: Reply,
    pid: Option<u32>,
    answer: Result<Value, CmdError>,
}

#[derive(Default)]
pub(super) struct Finishing {
    running: JoinSet<Finished>,
    pids: Vec<u32>,
}

impl Finishing {
    pub(super) fn run(&mut self, reply: Reply, capturing: Capturing) {
        let Capturing { pid, finish } = capturing;
        self.pids.extend(pid);
        self.running.spawn(async move {
            let answer = finish.await;
            Finished { reply, pid, answer }
        });
    }

    #[must_use]
    pub(super) fn pids(&self) -> &[u32] {
        &self.pids
    }

    pub(super) async fn one_answered(&mut self) {
        let Some(joined) = self.running.join_next().await else {
            return future::pending().await;
        };
        let finished = joined.expect("a capture never panics");
        if let Some(pid) = finished.pid {
            self.pids.retain(|&running| running != pid);
        }
        finished.reply.send(finished.answer);
    }
}
