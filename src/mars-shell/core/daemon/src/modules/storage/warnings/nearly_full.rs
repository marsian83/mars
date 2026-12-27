use crate::util::disk_space::DiskSpace;

const GIGABYTE: u64 = 1_000_000_000;
const SMALLEST_LIMIT: u64 = 2 * GIGABYTE;
const LARGEST_LIMIT: u64 = 10 * GIGABYTE;
const LAST_WARNING_FROM: u64 = GIGABYTE / 4;
const TWENTIETH: u64 = 20;
const TENTH: u64 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    Nothing,
    Warn,
    StillTrue,
    Eased,
}

#[must_use]
fn limit(total: u64) -> u64 {
    (total / TWENTIETH)
        .clamp(SMALLEST_LIMIT, LARGEST_LIMIT)
        .min(total / TENTH)
}

#[must_use]
pub(in super::super) fn is_low(space: DiskSpace) -> bool {
    space.free < limit(space.total)
}

#[must_use]
pub(super) fn judge(space: DiskSpace, warned_at: Option<u64>) -> Verdict {
    let limit = limit(space.total);
    match warned_at {
        None if is_low(space) => Verdict::Warn,
        None => Verdict::Nothing,
        Some(_) if space.free >= limit + limit / 2 => Verdict::Eased,
        Some(at) if at >= LAST_WARNING_FROM && space.free <= at / 2 => Verdict::Warn,
        Some(_) => Verdict::StillTrue,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk(total: u64, free: u64) -> DiskSpace {
        DiskSpace {
            total: total * GIGABYTE,
            free: free * GIGABYTE / 10,
        }
    }

    #[test]
    fn the_limit_fits_the_disk() {
        let limit_of = |total: u64| limit(total * GIGABYTE);
        assert_eq!(limit_of(2000), 10 * GIGABYTE);
        assert_eq!(limit_of(100), 5 * GIGABYTE);
        assert_eq!(limit_of(32), 2 * GIGABYTE);
        assert_eq!(limit_of(4), 4 * GIGABYTE / 10);
        assert_eq!(limit(0), 0);
    }

    #[test]
    fn a_filling_disk_is_told_of_once_and_again_each_time_what_is_left_halves() {
        let mut warned_at = None;
        let mut told = Vec::new();
        for free in (0..=120).rev() {
            let space = disk(500, free);
            if judge(space, warned_at) == Verdict::Warn {
                warned_at = Some(space.free);
                told.push(free);
            }
        }
        assert_eq!(told, [99, 49, 24, 12, 6, 3, 1]);
    }

    #[test]
    fn hovering_at_the_limit_is_told_of_once_and_clear_room_ends_it() {
        let at = Some(disk(500, 99).free);
        for free in [100, 99, 101, 120, 149, 60] {
            assert_eq!(judge(disk(500, free), at), Verdict::StillTrue, "{free}");
        }
        assert_eq!(judge(disk(500, 150), at), Verdict::Eased);
        assert_eq!(judge(disk(500, 99), None), Verdict::Warn);
    }

    #[test]
    fn a_disk_with_nothing_left_is_not_told_of_every_minute() {
        assert_eq!(judge(disk(500, 0), None), Verdict::Warn);
        assert_eq!(judge(disk(500, 0), Some(0)), Verdict::StillTrue);
    }
}
