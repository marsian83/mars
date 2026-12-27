const KILOBYTE: f64 = 1e3;
const MEGABYTE: f64 = 1e6;
const GIGABYTE: f64 = 1e9;
const WHOLE_FROM: f64 = 10.0;

#[must_use]
pub fn byte_words(bytes: u64) -> String {
    let bytes = bytes as f64;
    let (amount, unit) = if bytes >= GIGABYTE {
        (bytes / GIGABYTE, "GB")
    } else if bytes >= MEGABYTE {
        (bytes / MEGABYTE, "MB")
    } else {
        return format!("{:.0} KB", (bytes / KILOBYTE).max(1.0));
    };
    if amount >= WHOLE_FROM {
        format!("{amount:.0} {unit}")
    } else {
        format!("{amount:.1} {unit}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_as_they_do_in_the_ui() {
        assert_eq!(byte_words(0), "1 KB");
        assert_eq!(byte_words(4_200_000), "4.2 MB");
        assert_eq!(byte_words(640_000_000), "640 MB");
        assert_eq!(byte_words(1_960_000_000), "2.0 GB");
        assert_eq!(byte_words(98_100_000_000), "98 GB");
    }
}
