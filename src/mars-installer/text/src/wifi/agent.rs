#![expect(
    clippy::used_underscore_binding,
    reason = "zbus's interface macro passes on the arguments an agent method ignores"
)]

use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::oneshot;
use zbus::zvariant::OwnedObjectPath;
use zeroize::Zeroizing;

pub(super) const AGENT_PATH: &str = "/com/marslinux/installer/wifi_agent";
const NOT_PICKED: &str = "only the network being joined here gets a password";

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "net.connman.iwd.Agent.Error")]
pub(super) enum AgentError {
    #[zbus(error)]
    ZBus(zbus::Error),
    Canceled(String),
}

pub(super) struct Ask {
    pub(super) network: OwnedObjectPath,
    pub(super) answer: oneshot::Sender<Option<Zeroizing<String>>>,
}

pub(super) struct Agent {
    pub(super) asks: UnboundedSender<Ask>,
}

fn canceled() -> AgentError {
    AgentError::Canceled(NOT_PICKED.to_owned())
}

#[zbus::interface(name = "net.connman.iwd.Agent")]
impl Agent {
    #[expect(
        clippy::unused_self,
        reason = "zbus serves an interface's methods through &self"
    )]
    fn release(&self) {}

    async fn request_passphrase(&self, network: OwnedObjectPath) -> Result<String, AgentError> {
        let (answer, answered) = oneshot::channel();
        self.asks
            .send(Ask { network, answer })
            .map_err(|_| canceled())?;
        answered
            .await
            .ok()
            .flatten()
            .map(|passphrase| passphrase.as_str().to_owned())
            .ok_or_else(canceled)
    }

    #[expect(
        clippy::unused_self,
        reason = "zbus serves an interface's methods through &self"
    )]
    fn request_private_key_passphrase(
        &self,
        _network: OwnedObjectPath,
    ) -> Result<String, AgentError> {
        Err(canceled())
    }

    #[expect(
        clippy::unused_self,
        reason = "zbus serves an interface's methods through &self"
    )]
    fn request_user_name_and_password(
        &self,
        _network: OwnedObjectPath,
    ) -> Result<(String, String), AgentError> {
        Err(canceled())
    }

    #[expect(
        clippy::unused_self,
        reason = "zbus serves an interface's methods through &self"
    )]
    fn request_user_password(
        &self,
        _network: OwnedObjectPath,
        _user: String,
    ) -> Result<String, AgentError> {
        Err(canceled())
    }

    #[expect(
        clippy::unused_self,
        reason = "zbus serves an interface's methods through &self"
    )]
    fn cancel(&self, _reason: String) {}
}
