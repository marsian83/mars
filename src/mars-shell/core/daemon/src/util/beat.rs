use std::sync::Arc;

use tokio::sync::watch;

#[derive(Clone)]
pub struct Beat(Arc<watch::Sender<()>>);

pub struct Beats(watch::Receiver<()>);

impl Default for Beat {
    fn default() -> Beat {
        Beat(Arc::new(watch::Sender::new(())))
    }
}

impl Beat {
    pub fn awake_anyway(&self) {
        self.0.send_replace(());
    }

    #[must_use]
    pub fn follow(&self) -> Beats {
        Beats(self.0.subscribe())
    }
}

impl Beats {
    pub async fn next(&mut self) {
        if self.0.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::time;

    use super::*;

    const A_MOMENT: Duration = Duration::from_millis(50);

    #[tokio::test]
    async fn a_follower_hears_beats_it_was_late_for_once_and_then_waits() {
        let beat = Beat::default();
        let mut beats = beat.follow();
        beat.awake_anyway();
        beat.awake_anyway();
        beats.next().await;
        let another = time::timeout(A_MOMENT, beats.next()).await;
        assert!(another.is_err());
    }
}
