pub(super) fn mute_ms(muted: bool, end: Option<i64>) -> i64 {
    match (muted, end) {
        (false, _) => 0,
        (true, Some(end)) if end > 100_000_000_000 => end,
        (true, Some(end)) if end > 0 => end * 1000,
        (true, _) => -1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mutes() {
        assert_eq!(mute_ms(false, Some(5)), 0);
        assert_eq!(mute_ms(true, None), -1);
        assert_eq!(mute_ms(true, Some(-1)), -1);
        assert_eq!(mute_ms(true, Some(1_800_000_000)), 1_800_000_000_000);
        assert_eq!(mute_ms(true, Some(1_800_000_000_000)), 1_800_000_000_000);
    }
}
