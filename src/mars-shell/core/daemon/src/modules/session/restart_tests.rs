use std::future;
use std::time::Duration;

use super::restart;

const SOON: Duration = Duration::from_millis(20);

#[tokio::test]
async fn a_systemctl_that_never_answers_did_not_restart() {
    let refused = restart::answered_within(future::pending(), SOON)
        .await
        .unwrap_err();
    assert_eq!(
        (refused.code, refused.msg.as_str()),
        ("failed", "The computer didn't restart.")
    );
}
