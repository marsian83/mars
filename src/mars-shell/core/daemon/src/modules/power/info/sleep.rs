const SLEEP_DRAIN_HIGH_PERCENT_PER_HOUR: f64 = 1.5;
const GAUGE_STEP_PERCENT: f64 = 1.0;
const RATE_MIN_LOST_PERCENT: f64 = 3.0 * GAUGE_STEP_PERCENT;

#[must_use]
pub(crate) fn sleep_rate(lost: f64, hours: f64) -> Option<f64> {
    (hours > 0.0 && lost >= RATE_MIN_LOST_PERCENT).then(|| lost / hours)
}

#[must_use]
pub(crate) fn sleep_drained(lost: f64, hours: f64) -> bool {
    hours > 0.0 && (lost - GAUGE_STEP_PERCENT) / hours > SLEEP_DRAIN_HIGH_PERCENT_PER_HOUR
}
