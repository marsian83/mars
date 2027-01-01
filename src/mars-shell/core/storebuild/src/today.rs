use std::cmp::Reverse;
use std::collections::HashSet;
use std::convert::Infallible;
use std::fmt;
use std::str::FromStr;
use std::time::Duration;
use std::time::SystemTime;

use mars_store_catalog::AppEntry;
use mars_store_catalog::AppIndex;
use mars_store_catalog::Category;
use mars_store_catalog::Kind;
use mars_store_catalog::Recent;
use mars_store_catalog::Today;
use mars_store_catalog::TodayList;

use crate::curated::CuratedList;

const SECONDS_PER_DAY: u64 = 86_400;
const NO_REPEAT_DAYS: i64 = 60;
const RECENT_DAYS: u64 = 14;
const WEEK_APPS: usize = 2;
const FEATURED_POOL: usize = 150;
const LISTS_A_DAY: usize = 2;
const CATEGORY_LIST_APPS: usize = 4;
const THURSDAY_TO_MONDAY: i64 = 3;
const DAYS_PER_WEEK: i64 = 7;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub(crate) struct Day(pub(crate) i64);

impl Day {
    #[must_use]
    pub(crate) fn of(time: SystemTime) -> Day {
        let seconds = time
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        Day(i64::try_from(seconds / SECONDS_PER_DAY).unwrap_or(i64::MAX))
    }

    fn week(self) -> i64 {
        (self.0 + THURSDAY_TO_MONDAY).div_euclid(DAYS_PER_WEEK)
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Shown {
    pub(crate) day: Day,
    pub(crate) app: String,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub(crate) struct History {
    pub(crate) shown: Vec<Shown>,
}

impl FromStr for History {
    type Err = Infallible;

    fn from_str(text: &str) -> Result<History, Self::Err> {
        let shown = text
            .lines()
            .filter_map(|line| {
                let (day, app) = line.split_once('\t')?;
                Some(Shown {
                    day: Day(day.trim().parse().ok()?),
                    app: app.trim().to_owned(),
                })
            })
            .collect();
        Ok(History { shown })
    }
}

impl fmt::Display for History {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for shown in &self.shown {
            writeln!(formatter, "{}\t{}", shown.day.0, shown.app)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Changed<'a> {
    pub(crate) version: &'a str,
    pub(crate) date: SystemTime,
}

pub(crate) fn today<'a>(
    apps: &[AppEntry<'a>],
    changes: &[Changed<'a>],
    lists: &'a [CuratedList],
    history: &mut History,
    now: SystemTime,
) -> Today<'a> {
    let day = Day::of(now);
    let featured = app_of_the_day(apps, history, day);
    Today {
        day: featured,
        week: apps_of_the_week(apps, featured, day),
        lists: lists_of_the_day(apps, lists, day),
        recent: recently_updated(apps, changes, now),
    }
}

fn indexes(apps: &[AppEntry<'_>]) -> impl Iterator<Item = AppIndex> + use<> {
    (0..apps.len()).filter_map(|position| AppIndex::try_from(position).ok())
}

fn most_popular(apps: &[AppEntry<'_>], wanted: fn(&AppEntry<'_>) -> bool) -> Vec<AppIndex> {
    let mut pool: Vec<AppIndex> = indexes(apps)
        .filter(|index| wanted(&apps[index.position()]))
        .collect();
    pool.sort_by_key(|index| Reverse(apps[index.position()].app.popularity));
    pool.truncate(FEATURED_POOL);
    pool
}

fn is_rich_with_screenshots(entry: &AppEntry<'_>) -> bool {
    entry.app.kind == Kind::Rich && !entry.details.screenshots.is_empty()
}

fn can_be_app_of_the_day(entry: &AppEntry<'_>) -> bool {
    is_rich_with_screenshots(entry) && entry.app.brand.is_some()
}

fn app_of_the_day(apps: &[AppEntry<'_>], history: &mut History, day: Day) -> Option<AppIndex> {
    let find = |id: &str| {
        let position = apps.binary_search_by(|entry| entry.app.id.cmp(id)).ok()?;
        let index = AppIndex::try_from(position).ok()?;
        can_be_app_of_the_day(&apps[position]).then_some(index)
    };
    let already = history
        .shown
        .iter()
        .find(|shown| shown.day == day)
        .and_then(|shown| find(&shown.app));
    history
        .shown
        .retain(|shown| shown.day.0 > day.0 - NO_REPEAT_DAYS && shown.day < day);
    let featured = already.or_else(|| {
        let recent: HashSet<&str> = history
            .shown
            .iter()
            .map(|shown| shown.app.as_str())
            .collect();
        let eligible = most_popular(apps, can_be_app_of_the_day);
        let mut fresh: Vec<AppIndex> = eligible
            .iter()
            .copied()
            .filter(|index| !recent.contains(apps[index.position()].app.id))
            .collect();
        if fresh.is_empty() {
            fresh = eligible;
        }
        seeded_pick(&fresh, day.0)
    })?;
    history.shown.push(Shown {
        day,
        app: apps[featured.position()].app.id.to_owned(),
    });
    Some(featured)
}

fn week_seed(day: Day) -> i64 {
    day.week().wrapping_mul(DAYS_PER_WEEK).wrapping_add(1)
}

fn apps_of_the_week(apps: &[AppEntry<'_>], featured: Option<AppIndex>, day: Day) -> Vec<AppIndex> {
    let mut candidates = most_popular(apps, is_rich_with_screenshots);
    candidates
        .sort_by_cached_key(|index| seeded_rank(apps[index.position()].app.id, week_seed(day)));
    candidates
        .into_iter()
        .filter(|&index| Some(index) != featured)
        .take(WEEK_APPS)
        .collect()
}

fn seeded_rank(id: &str, seed: i64) -> u64 {
    id.bytes().fold(seed.cast_unsigned(), |state, byte| {
        mixed(state ^ u64::from(byte))
    })
}

fn seeded_pick(candidates: &[AppIndex], seed: i64) -> Option<AppIndex> {
    let length = u64::try_from(candidates.len()).expect("a candidate count fits in u64");
    let at = mixed(seed.cast_unsigned()).checked_rem(length)?;
    let at = usize::try_from(at).expect("a position below a usize length fits");
    candidates.get(at).copied()
}

fn mixed(state: u64) -> u64 {
    let mut value = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

fn lists_of_the_day<'a>(
    apps: &[AppEntry<'a>],
    curated: &'a [CuratedList],
    day: Day,
) -> Vec<TodayList<'a>> {
    let find = |id: &str| {
        let position = apps.binary_search_by(|entry| entry.app.id.cmp(id)).ok()?;
        AppIndex::try_from(position).ok()
    };
    let mut cycle: Vec<TodayList<'a>> = curated
        .iter()
        .map(|list| TodayList {
            title: &list.title,
            apps: list.apps.iter().filter_map(|id| find(id)).collect(),
        })
        .filter(|list| !list.apps.is_empty())
        .collect();
    for category in Category::ALL {
        let mut members: Vec<AppIndex> = indexes(apps)
            .filter(|index| {
                let entry = &apps[index.position()];
                entry.app.kind == Kind::Rich && entry.app.categories.contains(category)
            })
            .collect();
        members.sort_by_key(|index| Reverse(apps[index.position()].app.popularity));
        members.truncate(CATEGORY_LIST_APPS);
        if members.len() == CATEGORY_LIST_APPS {
            cycle.push(TodayList {
                title: category.name(),
                apps: members,
            });
        }
    }
    if cycle.is_empty() {
        return Vec::new();
    }
    let length = i64::try_from(cycle.len()).expect("a list count fits in i64");
    let first = (day.0 * i64::try_from(LISTS_A_DAY).expect("two fits in i64")).rem_euclid(length);
    let first = usize::try_from(first).expect("a remainder of a list count fits in usize");
    let shown = LISTS_A_DAY.min(cycle.len());
    (0..shown)
        .map(|step| cycle[(first + step) % cycle.len()].clone())
        .collect()
}

fn recently_updated<'a>(
    apps: &[AppEntry<'a>],
    changes: &[Changed<'a>],
    now: SystemTime,
) -> Vec<Recent<'a>> {
    let since = now - Duration::from_secs(RECENT_DAYS * SECONDS_PER_DAY);
    let mut recent: Vec<Recent<'a>> = indexes(apps)
        .zip(changes)
        .filter(|(index, changed)| {
            apps[index.position()].app.kind == Kind::Rich && changed.date >= since
        })
        .map(|(app, changed)| Recent {
            app,
            version: changed.version,
            date: changed.date,
        })
        .collect();
    recent.sort_by_key(|row| Reverse(row.date));
    recent
}

#[cfg(test)]
mod tests {
    use mars_store_catalog::App;
    use mars_store_catalog::Brand;
    use mars_store_catalog::Categories;
    use mars_store_catalog::Details;
    use mars_store_catalog::Link;
    use mars_store_catalog::Popularity;
    use mars_store_catalog::Screenshot;
    use mars_store_catalog::Source;

    use super::*;

    const IDS: [&str; 6] = ["a.One", "b.Two", "c.Three", "d.Four", "e.Five", "f.Six"];

    fn entry(id: &str) -> AppEntry<'_> {
        AppEntry {
            app: App {
                id,
                name: id,
                summary: "",
                package: id,
                icon: None,
                popularity: Popularity::from_percent(1.0),
                categories: Categories::of(&["Office"]),
                source: Source::Repo,
                link: Link::Id,
                kind: Kind::Rich,
                full_page: true,
                brand: Some(Brand {
                    light: [1, 2, 3],
                    dark: [1, 2, 3],
                }),
            },
            search: id,
            details: Details {
                screenshots: vec![Screenshot {
                    url: "https://example.org/shot.png",
                    width: 1,
                    height: 1,
                    blurhash: "",
                }],
                ..Details::default()
            },
        }
    }

    fn day(number: i64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(number.cast_unsigned() * SECONDS_PER_DAY)
    }

    #[test]
    fn the_app_of_the_day_does_not_repeat_within_sixty_days_and_stays_put_on_a_rerun() {
        let apps: Vec<AppEntry<'static>> = IDS.into_iter().map(entry).collect();
        let changes = vec![
            Changed {
                version: "1",
                date: day(0)
            };
            apps.len()
        ];
        let mut history = History::default();
        let mut picked = Vec::new();
        for number in 20_000..20_000 + 6 {
            let first = today(&apps, &changes, &[], &mut history, day(number)).day;
            let again = today(&apps, &changes, &[], &mut history, day(number)).day;
            assert_eq!(first, again);
            picked.push(first.unwrap());
        }
        let distinct: HashSet<AppIndex> = picked.iter().copied().collect();
        assert_eq!(distinct.len(), IDS.len());
        let history: History = history.to_string().parse().unwrap();
        assert_eq!(history.shown.len(), IDS.len());
    }

    #[test]
    fn weeks_start_on_mondays() {
        let monday = Day::of(day(20_423)).week();
        assert_eq!(Day::of(day(20_422)).week(), monday - 1);
        assert_eq!(Day::of(day(20_429)).week(), monday);
        assert_eq!(Day::of(day(20_430)).week(), monday + 1);
    }

    #[test]
    fn apps_of_the_week_change_on_mondays_or_to_make_room_for_the_app_of_the_day() {
        let ids: Vec<String> = (0..40).map(|number| format!("app.{number:02}")).collect();
        let apps: Vec<AppEntry<'_>> = ids.iter().map(|id| entry(id)).collect();
        let changes = vec![
            Changed {
                version: "1",
                date: day(0)
            };
            apps.len()
        ];
        let mut history = History::default();
        let shown: Vec<Today<'_>> = (20_423..=20_430)
            .map(|number| today(&apps, &changes, &[], &mut history, day(number)))
            .collect();
        let (this_week, next_week) = shown.split_at(7);
        let made_room = |featuring: &Today<'_>, beside: &Today<'_>| {
            featuring.day.is_some_and(|app| beside.week.contains(&app))
        };
        for (before, after) in this_week.iter().zip(&this_week[1..]) {
            assert!(
                before.week == after.week || made_room(before, after) || made_room(after, before)
            );
        }
        assert_eq!(this_week[0].week.len(), WEEK_APPS);
        assert_ne!(this_week[0].week, next_week[0].week);
    }

    #[test]
    fn list_cards_cycle_curated_lists_then_category_tops() {
        let apps: Vec<AppEntry<'static>> = IDS.into_iter().map(entry).collect();
        let curated = vec![
            CuratedList {
                title: "Write".to_owned(),
                apps: vec!["a.One".to_owned(), "gone.App".to_owned()],
            },
            CuratedList {
                title: "Nothing".to_owned(),
                apps: vec!["gone.App".to_owned()],
            },
        ];
        let first = lists_of_the_day(&apps, &curated, Day(0));
        assert_eq!(first.len(), 2);
        assert_eq!(first[0].title, "Write");
        assert_eq!(first[0].apps.len(), 1);
        assert_eq!(first[1].title, Category::Office.name());
        assert_eq!(first[1].apps.len(), CATEGORY_LIST_APPS);
    }
}
