use super::*;

#[test]
fn the_ring_is_whole_frames_and_not_loud() {
    let frames = ring_frames();
    assert_eq!(frames.len(), 50);
    assert!(frames.iter().all(|frame| frame.len() == FRAME));
    let peak = frames
        .iter()
        .flatten()
        .map(|s| s.unsigned_abs())
        .max()
        .unwrap();
    assert!(peak > 2000 && peak < 9000, "peak {peak}");
    assert!(frames.last().unwrap().iter().all(|&s| s == 0));
}

#[test]
fn the_ringback_is_two_buzzes_then_quiet() {
    let frames = ringback_frames();
    assert_eq!(frames.len(), 50);
    assert!(frames.iter().all(|frame| frame.len() == FRAME));
    let peak = frames
        .iter()
        .flatten()
        .map(|s| s.unsigned_abs())
        .max()
        .unwrap();
    assert!(peak > 2000 && peak < 5000, "peak {peak}");
    let sounding: Vec<bool> = frames
        .iter()
        .map(|frame| frame.iter().any(|&s| s != 0))
        .collect();
    let starts = sounding
        .windows(2)
        .filter(|pair| !pair[0] && pair[1])
        .count()
        + usize::from(sounding[0]);
    assert_eq!(starts, 2);
    assert!(!sounding.last().unwrap());
}

fn sh(script: &str, stdin: Stdio, stdout: Stdio) -> std::io::Result<Child> {
    Command::new("sh")
        .args(["-c", script])
        .stdin(stdin)
        .stdout(stdout)
        .kill_on_drop(true)
        .spawn()
}

#[tokio::test]
async fn a_microphone_that_ends_is_opened_again() {
    let opened = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let counted = Arc::clone(&opened);
    let frames = recording(move || {
        counted.fetch_add(1, Ordering::Relaxed);
        sh(
            &format!("head -c {} /dev/zero", FRAME * 4),
            Stdio::null(),
            Stdio::piped(),
        )
    })
    .unwrap();
    for _ in 0..7 {
        let frame = tokio::time::timeout(Duration::from_secs(3), frames.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(frame.len(), FRAME);
    }
    assert!(opened.load(Ordering::Relaxed) >= 4);
}

#[tokio::test]
async fn speakers_that_end_are_opened_again() {
    let opened = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let counted = Arc::clone(&opened);
    let frames = playing(move || {
        counted.fetch_add(1, Ordering::Relaxed);
        sh(
            &format!("head -c {} >/dev/null", FRAME * 2),
            Stdio::piped(),
            Stdio::null(),
        )
    })
    .unwrap();
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while opened.load(Ordering::Relaxed) < 3 && std::time::Instant::now() < until {
        frames.try_send(vec![0; FRAME]).ok();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(opened.load(Ordering::Relaxed) >= 3);
}
