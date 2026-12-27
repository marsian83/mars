use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use serde::Serialize;

use super::memory::{DriveMemory, Moment, Trouble};

const TOLD_AGAIN_AFTER: Duration = Duration::from_hours(7 * 24);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Drive {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) says_it_is_failing: bool,
    pub(super) out_of_spare: bool,
    pub(super) errors: Option<u64>,
    pub(super) worn: Option<u64>,
    pub(super) blocks: BTreeSet<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum State {
    Good,
    MayBeFailing,
    Failing,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(in super::super) struct Health {
    state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    worn: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    errors: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    Nothing,
    Warn,
    StillTrue,
}

pub(super) struct Look {
    pub(super) verdict: Verdict,
    pub(super) remembered: DriveMemory,
    pub(super) is_sure: bool,
}

fn troubles(drive: &Drive, before: &DriveMemory) -> Vec<Trouble> {
    let more_errors = drive
        .errors
        .zip(before.errors)
        .is_some_and(|(now, then)| now > then);
    [
        (drive.says_it_is_failing, Trouble::SaysItIsFailing),
        (drive.out_of_spare, Trouble::OutOfSpare),
        (more_errors, Trouble::MoreErrors),
    ]
    .into_iter()
    .filter_map(|(is_so, trouble)| is_so.then_some(trouble))
    .collect()
}

#[must_use]
pub(super) fn look(drive: &Drive, before: &DriveMemory, now: SystemTime) -> Look {
    let now = Moment::of(now);
    let troubles = troubles(drive, before);
    let is_sure = troubles.iter().any(|trouble| trouble.is_sure());
    let a_new_one = troubles
        .iter()
        .any(|trouble| !before.told.contains(trouble));
    let long_ago = before.told_at.is_away_from(now, TOLD_AGAIN_AFTER);
    let mut remembered = before.clone();
    remembered.errors = drive.errors.or(before.errors);
    remembered.seen_at = now;
    let verdict = if a_new_one || (long_ago && !troubles.is_empty()) {
        remembered.told.extend(troubles);
        remembered.told_at = now;
        remembered.dismissed = false;
        Verdict::Warn
    } else if !before.dismissed
        && (!troubles.is_empty() || before.told.contains(&Trouble::MoreErrors))
    {
        Verdict::StillTrue
    } else {
        Verdict::Nothing
    };
    Look {
        verdict,
        is_sure: is_sure || remembered.told.iter().any(|told| told.is_sure()),
        remembered,
    }
}

#[must_use]
pub(super) fn worst<'drives>(
    drives: impl Iterator<Item = (&'drives Drive, DriveMemory)>,
    now: SystemTime,
) -> Option<Health> {
    let healths = drives.map(|(drive, before)| {
        let look = look(drive, &before, now);
        Health {
            state: match (look.is_sure, look.remembered.told.is_empty()) {
                (true, _) => State::Failing,
                (false, true) => State::Good,
                (false, false) => State::MayBeFailing,
            },
            worn: drive.worn,
            errors: drive.errors,
        }
    });
    healths.max_by_key(|health| (health.state, health.worn))
}

#[cfg(test)]
mod tests {
    use std::time::UNIX_EPOCH;

    use super::*;

    fn day(number: u32) -> SystemTime {
        UNIX_EPOCH + Duration::from_hours(24) * (1000 + number)
    }

    fn with_errors(errors: u64) -> Drive {
        Drive {
            errors: Some(errors),
            ..Drive::default()
        }
    }

    #[test]
    fn errors_a_drive_already_had_say_nothing_and_new_ones_do() {
        let first = look(&with_errors(40), &DriveMemory::default(), day(1));
        assert_eq!(first.verdict, Verdict::Nothing);
        let same = look(&with_errors(40), &first.remembered, day(2));
        assert_eq!(same.verdict, Verdict::Nothing);
        let more = look(&with_errors(41), &same.remembered, day(3));
        assert_eq!(more.verdict, Verdict::Warn);
        let more_the_next_day = look(&with_errors(50), &more.remembered, day(4));
        assert_eq!(more_the_next_day.verdict, Verdict::StillTrue);
        let more_a_week_on = look(&with_errors(51), &more_the_next_day.remembered, day(11));
        assert_eq!(more_a_week_on.verdict, Verdict::Warn);
    }

    #[test]
    fn the_page_says_what_the_notes_said_and_the_worst_of_several_drives() {
        let known = look(&with_errors(40), &DriveMemory::default(), day(1)).remembered;
        let state = |drives: &[(Drive, DriveMemory)]| {
            let drives = drives.iter().map(|(drive, before)| (drive, before.clone()));
            worst(drives, day(2)).map(|health| health.state)
        };
        let old_errors = (with_errors(40), known.clone());
        let new_errors = (with_errors(41), known);
        let says_so = Drive {
            says_it_is_failing: true,
            ..Drive::default()
        };
        assert_eq!(state(&[]), None);
        assert_eq!(state(std::slice::from_ref(&old_errors)), Some(State::Good));
        assert_eq!(
            state(&[new_errors.clone(), old_errors.clone()]),
            Some(State::MayBeFailing)
        );
        let told = look(&says_so, &DriveMemory::default(), day(1)).remembered;
        assert_eq!(
            state(&[old_errors, new_errors, (Drive::default(), told)]),
            Some(State::Failing)
        );
    }

    #[test]
    fn a_dismissed_note_stays_away_until_the_week_is_over() {
        let failing = Drive {
            says_it_is_failing: true,
            ..Drive::default()
        };
        let mut told = look(&failing, &DriveMemory::default(), day(1)).remembered;
        told.dismissed = true;
        assert_eq!(look(&failing, &told, day(2)).verdict, Verdict::Nothing);
        let a_week_on = look(&failing, &told, day(8));
        assert_eq!(a_week_on.verdict, Verdict::Warn);
        assert!(!a_week_on.remembered.dismissed);
    }

    #[test]
    fn a_count_that_starts_over_or_cannot_be_read_is_no_error() {
        let before = look(&with_errors(9), &DriveMemory::default(), day(1)).remembered;
        let unread = look(&Drive::default(), &before, day(2));
        assert_eq!(unread.verdict, Verdict::Nothing);
        assert_eq!(unread.remembered.errors, Some(9));
        let started_over = look(&with_errors(0), &before, day(2));
        assert_eq!(started_over.verdict, Verdict::Nothing);
    }

    #[test]
    fn a_failing_drive_is_told_of_at_once_weekly_and_for_each_new_reason() {
        let failing = Drive {
            says_it_is_failing: true,
            ..Drive::default()
        };
        let first = look(&failing, &DriveMemory::default(), day(100));
        assert_eq!(first.verdict, Verdict::Warn);
        let verdict_on = |number| look(&failing, &first.remembered, day(number)).verdict;
        assert_eq!(verdict_on(106), Verdict::StillTrue);
        assert_eq!(verdict_on(107), Verdict::Warn);
        let worse = Drive {
            out_of_spare: true,
            ..failing.clone()
        };
        let worse = look(&worse, &first.remembered, day(101));
        assert_eq!(worse.verdict, Verdict::Warn);
    }

    #[test]
    fn a_drive_that_once_said_it_is_failing_is_never_said_to_be_only_perhaps() {
        let before = look(&with_errors(1), &DriveMemory::default(), day(1)).remembered;
        let more_errors = look(&with_errors(2), &before, day(2));
        assert_eq!(more_errors.verdict, Verdict::Warn);
        assert!(!more_errors.is_sure);
        let says_so = Drive {
            says_it_is_failing: true,
            ..with_errors(2)
        };
        let says_so = look(&says_so, &more_errors.remembered, day(3));
        assert_eq!(says_so.verdict, Verdict::Warn);
        assert!(says_so.is_sure);
        let unread = look(&Drive::default(), &says_so.remembered, day(4));
        assert_eq!(unread.verdict, Verdict::StillTrue);
        assert!(unread.is_sure);
    }
}
