use super::*;

#[test]
fn pings_come_fast_at_first_then_settle() {
    let mut device = DeviceSound::new("key".to_owned(), "Tab".to_owned(), Some(Via::Network));
    let start = Instant::now();
    assert!(!device.ping_due(start));
    device.sounding(start);
    assert!(device.ping_due(start));
    assert!(!device.ping_due(start));
    assert!(device.ping_due(start + FAST_PING_EVERY));
    let later = start + FAST_PINGS_FOR + Duration::from_millis(1);
    assert!(device.ping_due(later));
    assert_eq!(device.next_wake(), Some(later + PING_EVERY));
    device.quiet();
    assert_eq!(device.next_wake(), None);
}

#[test]
fn a_retry_that_comes_due_while_unlinked_doesnt_keep_the_loop_awake() {
    let mut device = DeviceSound::new("key".to_owned(), "Tab".to_owned(), Some(Via::Network));
    let start = Instant::now();
    device.retry_later(NodeKind::Speaker, start);
    device.unlinked_since = Some(start);
    device.link_lost();
    let due = start + RESTART_AFTER;
    assert_eq!(device.next_wake(), Some(due));
    assert!(!device.node_due(NodeKind::Speaker, due));
    assert_eq!(device.next_wake(), None);
    device.unlinked_since = None;
    assert!(device.node_due(NodeKind::Speaker, due));
}

#[test]
fn the_device_output_latency_moves_the_reported_latency() {
    let mut device = DeviceSound::new("key".to_owned(), "Tab".to_owned(), Some(Via::Network));
    assert_eq!(
        device.latency,
        speaker::NETWORK_BUDGET + speaker::UNKNOWN_OUTPUT_LATENCY
    );
    device.device_told(&serde_json::json!({
        "speaker": "playing", "microphone": "idle", "outputLatencyMs": 22
    }));
    assert_eq!(
        device.latency,
        speaker::NETWORK_BUDGET + Duration::from_millis(22)
    );
    device.moved(Some(Via::Cable));
    assert_eq!(
        device.latency,
        speaker::CABLE_BUDGET + Duration::from_millis(22)
    );
}

#[test]
fn a_device_without_nodes_shows_both_off() {
    let device = DeviceSound::new("key".to_owned(), "Tab".to_owned(), Some(Via::Network));
    assert_eq!(device.row(true).3, STARTING);
    assert_eq!(
        device.row(false),
        (
            "key".to_owned(),
            "Tab".to_owned(),
            String::new(),
            OFF.to_owned(),
            String::new(),
            OFF.to_owned()
        )
    );
}
