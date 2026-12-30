use std::sync::Arc;
use std::time::Duration;

use tokio::time::{sleep, timeout};

use super::serve;
use crate::gmail::stand_in::{StoodInMail, signed_in};
use crate::lock::lock;

const REFUSED_LOOKS: usize = 2;

async fn times_asked_whom_you_wrote_to(refused: &'static str) -> usize {
    let mail = StoodInMail {
        uid: 1,
        thread: 7,
        ..StoodInMail::default()
    };
    let (gm, mailbox) = signed_in(vec![mail]).await;
    lock(&mailbox).refused_when_asked = Some(refused);
    let serving = {
        let gm = Arc::clone(&gm);
        tokio::spawn(async move { serve(&gm).await })
    };
    for looks in 1..=REFUSED_LOOKS {
        gm.changed.notify_one();
        timeout(Duration::from_secs(10), async {
            while lock(&mailbox).refusals < looks || gm.work.try_lock().is_err() {
                sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        sleep(Duration::from_millis(50)).await;
    }
    serving.abort();
    let asked = &lock(&mailbox).asked;
    asked
        .iter()
        .filter(|asked| asked.contains("in:sent"))
        .count()
}

#[tokio::test]
async fn one_refused_thread_does_not_stop_the_daily_look_at_whom_you_wrote_to() {
    assert_eq!(times_asked_whom_you_wrote_to("X-GM-THRID 7").await, 1);
}

#[tokio::test]
async fn a_gmail_that_refuses_the_whole_look_is_asked_nothing_more() {
    assert_eq!(times_asked_whom_you_wrote_to("in:inbox").await, 0);
}
