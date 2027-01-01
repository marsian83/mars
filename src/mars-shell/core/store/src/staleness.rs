use std::fs;
use std::path::Path;
use std::time::Duration;
use std::time::SystemTime;

const STALE_AFTER: Duration = Duration::from_hours(24);

#[must_use]
pub(crate) fn is_stale(path: &Path, now: SystemTime) -> bool {
    let Ok(changed) = fs::metadata(path).and_then(|meta| meta.modified()) else {
        return true;
    };
    match now.duration_since(changed) {
        Ok(age) => age > STALE_AFTER,
        Err(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::process;

    use super::*;

    const HOUR: Duration = Duration::from_hours(1);

    #[test]
    fn a_file_is_stale_when_missing_over_a_day_old_or_dated_in_the_future() {
        let path = env::temp_dir().join(format!("mars-store-staleness-{}", process::id()));
        fs::remove_file(&path).ok();
        assert!(is_stale(&path, SystemTime::now()));
        fs::write(&path, "").unwrap();
        let changed = fs::metadata(&path).unwrap().modified().unwrap();
        assert!(!is_stale(&path, changed + HOUR));
        assert!(is_stale(&path, changed + STALE_AFTER + HOUR));
        assert!(is_stale(&path, changed - HOUR));
        fs::remove_file(&path).unwrap();
    }
}
