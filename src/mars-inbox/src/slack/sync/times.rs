const MICROSECONDS: i64 = 1_000_000;

pub(in crate::slack) fn seconds(ts: &str) -> i64 {
    ts.split('.')
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

pub(super) fn ts_key(ts: &str) -> (i64, i64) {
    let (s, us) = ts.split_once('.').unwrap_or((ts, "0"));
    (
        s.parse().unwrap_or(0),
        format!("{us:0<6}")
            .get(..6)
            .and_then(|us| us.parse().ok())
            .unwrap_or(0),
    )
}

pub(in crate::slack) fn later(a: &str, b: &str) -> bool {
    ts_key(a) > ts_key(b)
}

pub(in crate::slack) fn just_before(ts: &str) -> String {
    let (s, us) = ts_key(ts);
    let total = s * MICROSECONDS + us - 1;
    format!("{}.{:06}", total / MICROSECONDS, total % MICROSECONDS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slack_times_order_by_seconds_then_microseconds() {
        assert_eq!(seconds("1700000000.000100"), 1_700_000_000);
        assert!(later("1700000000.000200", "1700000000.000100"));
        assert!(later("1700000001.0", "1700000000.999999"));
        assert!(!later("1700000000.000100", "1700000000.000100"));
        assert!(later("1700000000.1", "1700000000.000200"));
        assert_eq!(just_before("1700000000.000100"), "1700000000.000099");
        assert_eq!(just_before("1700000000.000000"), "1699999999.999999");
    }
}
