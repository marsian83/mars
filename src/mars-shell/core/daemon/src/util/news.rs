use tokio::sync::watch;

#[derive(Clone, Default)]
pub struct News(watch::Sender<()>);

impl News {
    pub fn tell(&self) {
        self.0.send_replace(());
    }

    #[must_use]
    pub fn follow(&self) -> watch::Receiver<()> {
        self.0.subscribe()
    }
}
