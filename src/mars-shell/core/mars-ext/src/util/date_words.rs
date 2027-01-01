use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

static MONTH_FIRST: AtomicBool = AtomicBool::new(false);
static HOURS24: AtomicBool = AtomicBool::new(true);

pub fn write_month_first(month_first: bool) {
    MONTH_FIRST.store(month_first, Ordering::Relaxed);
}

pub fn write_hours24(hours24: bool) {
    HOURS24.store(hours24, Ordering::Relaxed);
}

#[must_use]
pub fn time() -> &'static str {
    time_in(HOURS24.load(Ordering::Relaxed))
}

#[must_use]
pub fn time_in(hours24: bool) -> &'static str {
    if hours24 { "%H:%M" } else { "%-I:%M %p" }
}

fn ordered(day_first: &'static str, month_first: &'static str) -> &'static str {
    if MONTH_FIRST.load(Ordering::Relaxed) {
        month_first
    } else {
        day_first
    }
}

#[must_use]
pub fn day() -> &'static str {
    ordered("%-d %b", "%b %-d")
}

#[must_use]
pub fn day_and_year() -> &'static str {
    ordered("%-d %b %Y", "%b %-d, %Y")
}

#[must_use]
pub fn weekday_and_day() -> &'static str {
    ordered("%a %-d %b", "%a %b %-d")
}

#[must_use]
pub fn long_day() -> &'static str {
    ordered("%-d %B", "%B %-d")
}

#[must_use]
pub fn long_day_and_year() -> &'static str {
    ordered("%-d %B %Y", "%B %-d, %Y")
}

#[must_use]
pub fn long_weekday_and_day() -> &'static str {
    ordered("%A %-d %B", "%A, %B %-d")
}
