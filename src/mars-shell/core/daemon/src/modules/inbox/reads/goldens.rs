use jiff::tz::TimeZone;

use super::details::length_name;
use super::receipts::receipt_when;
use super::*;

const GOLDENS: &str = include_str!("../../../../../goldens/inbox_look.jsonl");

#[test]
fn receipt_times_and_lengths_against_their_python() {
    let mut zones: HashMap<String, TimeZone> = HashMap::new();
    let (mut times, mut lengths) = (0, 0);
    for line in GOLDENS.lines() {
        let c: Value = serde_json::from_str(line).unwrap();
        if let Some(receipt) = c.get("receipt").and_then(Value::as_str) {
            let zone = c["zone"].as_str().unwrap();
            let tz = zones
                .entry(zone.to_string())
                .or_insert_with(|| TimeZone::get(zone).unwrap());
            let (now, t) = (c["now"].as_i64().unwrap(), c["t"].as_i64().unwrap());
            assert_eq!(receipt_when(t, now, tz), receipt, "{line}");
            times += 1;
        } else if let Some(seconds) = c.get("expiration").and_then(Value::as_i64) {
            assert_eq!(length_name(seconds), c["out"].as_str().unwrap(), "{line}");
            lengths += 1;
        }
    }
    assert_eq!((times, lengths), (5100, 9));
}
