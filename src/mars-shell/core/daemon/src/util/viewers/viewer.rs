use super::pipewire_readers::{self, Reader, Source};
use crate::util::desktop;
use crate::util::requester::Requester;

const UNKNOWN_KEY: &str = "unknown";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Viewer {
    pub key: String,
    pub name: Option<String>,
    pub icon: Option<String>,
}

impl Viewer {
    pub(crate) fn unknown() -> Viewer {
        Viewer {
            key: UNKNOWN_KEY.to_string(),
            name: None,
            icon: None,
        }
    }

    pub(crate) fn named(name: String, icon: Option<String>) -> Viewer {
        if name.trim().is_empty() {
            return Viewer::unknown();
        }
        Viewer {
            key: name.to_lowercase(),
            name: Some(name),
            icon,
        }
    }

    pub(crate) async fn of_process(pid: u32) -> Option<Viewer> {
        let requester = Requester::of(pid).await?;
        let name = requester.app.unwrap_or(requester.process);
        Some(Viewer::named(name, requester.icon))
    }

    pub(crate) async fn all_reading(source: &Source) -> Vec<Viewer> {
        let mut viewers = Vec::new();
        for reader in pipewire_readers::reading_from(source).await {
            viewers.push(match reader {
                Reader::Process(pid) => Viewer::of_process(pid)
                    .await
                    .unwrap_or_else(Viewer::unknown),
                Reader::Sandboxed(app_id) => Viewer::sandboxed(&app_id),
            });
        }
        viewers
    }

    fn sandboxed(app_id: &str) -> Viewer {
        match desktop::installed_apps().app_for(app_id) {
            Some(app) => Viewer::named(app.name, app.icon),
            None => Viewer::named(app_id.to_string(), None),
        }
    }
}
