use std::sync::{Arc, LazyLock};

use anyhow::{Context, Result};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_rustls::rustls::pki_types::ServerName;
use tokio_rustls::rustls::{ClientConfig, RootCertStore};

pub(super) type Wire = TlsStream<TcpStream>;

const HOST: &str = "imap.gmail.com";
const PORT: u16 = 993;

static TLS: LazyLock<TlsConnector> = LazyLock::new(|| {
    let roots = RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    TlsConnector::from(Arc::new(
        ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth(),
    ))
});

pub(super) async fn dial() -> Result<Wire> {
    let tcp = TcpStream::connect((HOST, PORT))
        .await
        .context("reaching Gmail")?;
    tcp.set_nodelay(true)?;
    TLS.connect(ServerName::try_from(HOST)?, tcp)
        .await
        .context("Gmail's certificate")
}
