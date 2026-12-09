use std::cmp::Ordering;
use std::collections::HashMap;
use std::collections::HashSet;

use jiff::civil::DateTime;
use jiff::civil::Time;

use super::ical::Moment;
use super::ical::TimeDelta;

mod adapter;
mod moment_math;
mod rule_set;
mod rules;

pub(super) use adapter::EventAdapter;
pub(super) use adapter::Occurrence;
pub(super) use adapter::TimeReader;
pub(super) use rules::SeriesError;

use adapter::QueryWidening;
use moment_math::compare;
use moment_math::recurrence_ids;
use moment_math::shifted;
use moment_math::shifted_back;
use moment_math::span_contains;
use rule_set::RuleSet;

#[derive(Default)]
struct Found<'calendar> {
    occurrences: Vec<Occurrence<'calendar>>,
    starts: Vec<Moment>,
    modifications: HashSet<usize>,
}

pub(super) struct Series<'series, 'calendar> {
    components: &'series [EventAdapter<'calendar>],
    core: Option<usize>,
    modified: HashMap<DateTime, usize>,
    this_and_future: Vec<DateTime>,
    modifications: Vec<usize>,
    rules: Option<RuleSet>,
    widening: QueryWidening,
}

impl<'series, 'calendar> Series<'series, 'calendar> {
    pub(super) fn new(
        components: &'series [EventAdapter<'calendar>],
        reader: &TimeReader,
    ) -> Result<Series<'series, 'calendar>, SeriesError> {
        let mut core: Option<usize> = None;
        let mut modified: HashMap<DateTime, usize> = HashMap::new();
        let mut this_and_future: Vec<DateTime> = Vec::new();
        for (index, adapter) in components.iter().enumerate() {
            if !adapter.is_modification() {
                if core.is_none_or(|current| components[current].sequence < adapter.sequence) {
                    core = Some(index);
                }
                continue;
            }
            for id in &adapter.recurrence_ids {
                let kept = modified
                    .get(id)
                    .is_some_and(|&other| components[other].sequence >= adapter.sequence);
                if !kept {
                    modified.insert(*id, index);
                }
            }
            if adapter.this_and_future {
                this_and_future.push(adapter.recurrence_ids[0]);
            }
        }
        this_and_future.sort();
        let mut modifications: Vec<usize> = modified.values().copied().collect();
        modifications.sort_unstable();
        modifications.dedup();
        let rules = core
            .map(|index| RuleSet::new(&components[index], reader))
            .transpose()?;
        let mut widening = core
            .map(|index| components[index].extend_query_span_by())
            .unwrap_or_default();
        for id in &this_and_future {
            let other = components[modified[id]].extend_query_span_by();
            widening.before = widening.before.max(other.before);
            widening.after = widening.after.max(other.after);
        }
        Ok(Series {
            components,
            core,
            modified,
            this_and_future,
            modifications,
            rules,
            widening,
        })
    }

    pub(super) fn between(&self, from: &Moment, to: &Moment) -> Vec<Occurrence<'calendar>> {
        let mut found = Found::default();
        self.add_rule_occurrences(from, to, &mut found);
        self.add_modifications(from, to, &mut found);
        found.occurrences
    }

    fn add_rule_occurrences(&self, from: &Moment, to: &Moment, found: &mut Found<'calendar>) {
        let (Some(rules), Some(core)) = (&self.rules, self.core) else {
            return;
        };
        let query_from = shifted_back(from, self.widening.before);
        let query_to = shifted(to, self.widening.after);
        for start in rules.starts_between(&query_from, &query_to) {
            let ids = recurrence_ids(&start);
            let returned = found
                .starts
                .iter()
                .any(|other| compare(other, &start) == Ordering::Equal);
            if returned || rules.excludes(&start, &ids) {
                continue;
            }
            let modification = ids
                .iter()
                .fold(None, |found, id| self.modified.get(id).copied().or(found));
            let occurrence = match modification {
                None => {
                    found.starts.push(start.clone());
                    self.occurrence_from_rules(rules, core, &start, &ids)
                }
                Some(index) => {
                    if !found.modifications.insert(index) {
                        continue;
                    }
                    self.components[index].occurrence()
                }
            };
            if span_contains(from, to, &occurrence.start, &occurrence.end) {
                found.occurrences.push(occurrence);
            }
        }
    }

    fn occurrence_from_rules(
        &self,
        rules: &RuleSet,
        core: usize,
        start: &Moment,
        ids: &[DateTime],
    ) -> Occurrence<'calendar> {
        let owner = &self.components[self.owner_of(core, ids[0])];
        let start = shifted(start, owner.move_recurrences_by());
        let length = rules
            .replaced_length(ids)
            .unwrap_or_else(|| owner.duration());
        let end = shifted(&start, length);
        Occurrence {
            component: owner.component,
            start: rules.original_type(start),
            end: rules.original_type(end),
        }
    }

    fn owner_of(&self, core: usize, id: DateTime) -> usize {
        self.this_and_future
            .iter()
            .take_while(|moved_from| **moved_from < id)
            .last()
            .map_or(core, |moved_from| self.modified[moved_from])
    }

    fn add_modifications(&self, from: &Moment, to: &Moment, found: &mut Found<'calendar>) {
        for &index in &self.modifications {
            if found.modifications.contains(&index) {
                continue;
            }
            let adapter = &self.components[index];
            if let Some(rules) = &self.rules
                && self.core_skips(rules, adapter)
            {
                continue;
            }
            if span_contains(from, to, &adapter.start, &adapter.end) {
                found.modifications.insert(index);
                found.occurrences.push(adapter.occurrence());
            }
        }
    }

    fn core_skips(&self, rules: &RuleSet, adapter: &EventAdapter) -> bool {
        if rules.excludes_id(&adapter.recurrence_ids) {
            return true;
        }
        let older_than_core = adapter.has_recurrence_rules()
            && adapter.is_modification()
            && adapter.sequence < rules.sequence;
        older_than_core && !self.rules_reach(rules, adapter)
    }

    fn rules_reach(&self, rules: &RuleSet, adapter: &EventAdapter) -> bool {
        let day = Moment::Floating(
            adapter.recurrence_ids[0]
                .date()
                .to_datetime(Time::midnight()),
        );
        let next_day = shifted(&day, TimeDelta::DAY);
        let query_from = shifted_back(&day, self.widening.before);
        let query_to = shifted(&next_day, self.widening.after);
        rules
            .starts_between(&query_from, &query_to)
            .iter()
            .any(|start| {
                let ids = recurrence_ids(start);
                !rules.excludes(start, &ids)
                    && ids.iter().any(|id| adapter.recurrence_ids.contains(id))
            })
    }
}
