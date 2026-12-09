#![expect(clippy::unwrap_used, reason = "tests stop at the first surprise")]

use std::collections::HashMap;
use std::time::Duration;
use std::time::Instant;

use zbus::Proxy;
use zbus::zvariant::OwnedValue;

const INSTANT: Duration = Duration::from_secs(1);

#[expect(
    dead_code,
    reason = "the shared rig has more helpers than this test needs"
)]
mod common;

use common::Running;
use common::link_proxy;

fn start() -> (Running, String) {
    common::spawn(
        &format!("mars-link-setup-test-{}", std::process::id()),
        |daemon, folder| {
            daemon
                .arg("--state")
                .arg(folder.join("state"))
                .env("MARS_PREFIX", folder.join("prefix"));
        },
    )
}

async fn refusal(proxy: &Proxy<'_>, method: &str) -> String {
    match proxy.call_method(method, &()).await {
        Err(zbus::Error::MethodError(_, Some(words), _)) => words,
        other => panic!("{method} should be refused, got {other:?}"),
    }
}

#[tokio::test]
async fn setup_says_why_it_cannot_start_and_pairing_answers_at_once() {
    let (running, address) = start();
    let proxy = link_proxy(&address).await;

    let status: HashMap<String, OwnedValue> = proxy.call("Setup", &()).await.unwrap();
    assert_eq!(String::try_from(status["state"].clone()).unwrap(), "off");
    assert_eq!(String::try_from(status["closed"].clone()).unwrap(), "");
    assert_eq!(u64::try_from(status["sent"].clone()).unwrap(), 0);

    assert_eq!(
        refusal(&proxy, "StartSetup").await,
        "the app isn't available on this laptop"
    );
    let app = running.state.join("prefix/share/mars/link/mars-link.apk");
    std::fs::create_dir_all(app.parent().unwrap()).unwrap();
    std::fs::write(&app, b"PK not really an app").unwrap();
    assert_eq!(
        refusal(&proxy, "StartSetup").await,
        "setting up a phone needs this laptop's Wi-Fi"
    );
    proxy.call_method("StopSetup", &()).await.unwrap();

    let asked = Instant::now();
    let code: String = proxy.call("StartPairing", &()).await.unwrap();
    assert!(code.starts_with("mars-link:1:"));
    assert!(asked.elapsed() < INSTANT, "took {:?}", asked.elapsed());
    proxy.call_method("CancelPairing", &()).await.unwrap();
}
