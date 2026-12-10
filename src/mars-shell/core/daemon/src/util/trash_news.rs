use tokio::sync::watch;

#[derive(Clone)]
pub struct TrashNews {
    touched: watch::Sender<()>,
}

impl Default for TrashNews {
    fn default() -> TrashNews {
        TrashNews {
            touched: watch::Sender::new(()),
        }
    }
}

impl TrashNews {
    pub fn touched(&self) {
        self.touched.send_replace(());
    }

    #[must_use]
    pub fn follow(&self) -> watch::Receiver<()> {
        self.touched.subscribe()
    }
}
