const EPOCH_MARK: char = ':';
const RELEASE_MARK: char = '-';

#[must_use]
pub(crate) fn shown_version(full: &str) -> &str {
    let without_epoch = match full.split_once(EPOCH_MARK) {
        Some((epoch, rest))
            if !epoch.is_empty() && epoch.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            rest
        }
        _ => full,
    };
    without_epoch
        .rsplit_once(RELEASE_MARK)
        .map_or(without_epoch, |(version, _)| version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_see_the_version_without_its_epoch_or_release() {
        assert_eq!(shown_version("146.0-1"), "146.0");
        assert_eq!(shown_version("1:1.6.12-1"), "1.6.12");
        assert_eq!(shown_version("7.1.0.r9.g54d9411-4"), "7.1.0.r9.g54d9411");
        assert_eq!(shown_version("2.0"), "2.0");
        assert_eq!(shown_version("12:3.1-2.1"), "3.1");
    }
}
