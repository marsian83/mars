use std::time::Duration;
use std::time::Instant;

const REPORT_EVERY: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub done_bytes: u64,
    pub total_bytes: u64,
}

pub(crate) struct ProgressReport<'report> {
    on_progress: &'report mut dyn FnMut(Progress),
    progress: Progress,
    last_sent: Option<Instant>,
}

impl<'report> ProgressReport<'report> {
    pub(crate) fn new(total_bytes: u64, on_progress: &'report mut dyn FnMut(Progress)) -> Self {
        Self {
            on_progress,
            progress: Progress {
                done_bytes: 0,
                total_bytes,
            },
            last_sent: None,
        }
    }

    pub(crate) fn advance(&mut self, bytes: u64) {
        self.progress.done_bytes += bytes;
        if self
            .last_sent
            .is_none_or(|sent| sent.elapsed() >= REPORT_EVERY)
        {
            self.send();
        }
    }

    pub(crate) fn finish(&mut self) {
        self.send();
    }

    fn send(&mut self) {
        (self.on_progress)(self.progress);
        self.last_sent = Some(Instant::now());
    }
}
