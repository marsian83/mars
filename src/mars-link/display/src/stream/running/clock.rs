use rustix::time::ClockId;

const MICROS_PER_SECOND: u64 = 1_000_000;
const NANOS_PER_MICRO: u64 = 1_000;
const MILLIS_PER_SECOND: u64 = 1_000;
const NANOS_PER_MILLI: u64 = 1_000_000;

fn monotonic() -> rustix::time::Timespec {
    rustix::time::clock_gettime(ClockId::Monotonic)
}

pub(super) fn monotonic_us() -> u64 {
    let now = monotonic();
    let seconds = u64::try_from(now.tv_sec).unwrap_or_default();
    let nanos = u64::try_from(now.tv_nsec).unwrap_or_default();
    seconds * MICROS_PER_SECOND + nanos / NANOS_PER_MICRO
}

pub(super) fn monotonic_ms() -> u32 {
    let now = monotonic();
    let seconds = u64::try_from(now.tv_sec).unwrap_or_default();
    let nanos = u64::try_from(now.tv_nsec).unwrap_or_default();
    let millis = seconds * MILLIS_PER_SECOND + nanos / NANOS_PER_MILLI;
    u32::try_from(millis & u64::from(u32::MAX)).unwrap_or_default()
}
