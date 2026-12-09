use super::groups::GROUPS;
use super::kitchen::Kitchen;
use super::scoring::{frecency, score};
use super::section::{Asked, Item, Section, SectionKind, Suggestion};
use super::state::State;
use super::{Data, without_variation_selectors, words};
use crate::util::py;

const FREQUENT_TITLE: &str = "Frequently Used";
const SEARCH_TITLE: &str = "Search Results";
const PICK_TO_MIX_TITLE: &str = "Pick an Emoji to Mix";
const FREQUENT_MAX: usize = 27;
const SUGGESTIONS_OFFERED: usize = 30;
const MOST_FRECENCY_BONUS: f64 = 4.0;

impl Data {
    #[must_use]
    fn frequent(&self, state: &State, now: f64) -> Vec<usize> {
        let mut ranked: Vec<(f64, &String)> = state
            .uses
            .iter()
            .filter(|(base, _)| self.by_base.contains_key(*base))
            .map(|(base, stamps)| (frecency(stamps, now), base))
            .collect();
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| b.1.cmp(a.1)));
        ranked
            .into_iter()
            .take(FREQUENT_MAX)
            .map(|(_, base)| self.by_base[base])
            .collect()
    }

    fn searched(&self, among: impl Iterator<Item = usize>, terms: &[String]) -> Vec<usize> {
        let mut scored: Vec<(usize, usize, usize)> = among
            .filter_map(|index| {
                let emoji = &self.emoji[index];
                score(emoji, terms).map(|points| (points, emoji.order, index))
            })
            .collect();
        scored.sort_unstable();
        scored.into_iter().map(|(_, _, index)| index).collect()
    }

    #[must_use]
    pub(crate) fn sections(&self, asked: &Asked, state: &State, now: f64) -> Vec<Section> {
        match asked.tab {
            "kaomoji" => self.kaomoji_sections(asked.terms),
            "kitchen" => asked
                .kitchen
                .map(|kitchen| self.kitchen_sections(kitchen, asked.base, asked.terms))
                .unwrap_or_default(),
            _ if !asked.terms.is_empty() => {
                let found = self.searched(0..self.emoji.len(), asked.terms);
                vec![Section::of_emoji(SEARCH_TITLE, found)]
            }
            tab => self.browsed_sections(tab, state, now),
        }
    }

    fn kaomoji_sections(&self, terms: &[String]) -> Vec<Section> {
        let all = 0..self.kaomoji.len();
        if !terms.is_empty() {
            let found = all.filter(|&index| {
                let hay = &self.kaomoji[index].hay;
                terms.iter().all(|term| hay.contains(term.as_str()))
            });
            return vec![Section::of_kaomoji(SEARCH_TITLE, found)];
        }
        let mut section_order: Vec<&str> = Vec::new();
        for kao in &self.kaomoji {
            if !section_order.contains(&kao.section.as_str()) {
                section_order.push(&kao.section);
            }
        }
        section_order
            .into_iter()
            .map(|title| {
                let members = all
                    .clone()
                    .filter(|&index| self.kaomoji[index].section == title);
                Section::of_kaomoji(title, members)
            })
            .collect()
    }

    fn kitchen_sections(
        &self,
        kitchen: &Kitchen,
        base: Option<usize>,
        terms: &[String],
    ) -> Vec<Section> {
        let Some(base) = base else {
            let bases = (0..self.emoji.len()).filter(|&index| {
                kitchen.has(&without_variation_selectors(&self.emoji[index].base))
            });
            let bases: Vec<usize> = if terms.is_empty() {
                bases.collect()
            } else {
                self.searched(bases, terms)
            };
            return vec![Section::of_emoji(PICK_TO_MIX_TITLE, bases)];
        };
        let base_glyph = &self.emoji[base].base;
        let mut mixes: Vec<Item> = Vec::new();
        for pair in py::split(kitchen.mixes(&without_variation_selectors(base_glyph))) {
            let Some((partner_glyph, path)) = pair.split_once('=') else {
                continue;
            };
            let Some(&partner) = self.by_bare_base.get(partner_glyph) else {
                continue;
            };
            if terms.is_empty() || score(&self.emoji[partner], terms).is_some() {
                mixes.push(Item::Mix {
                    partner,
                    path: path.to_string(),
                });
            }
        }
        mixes.sort_by_key(|mix| match mix {
            Item::Mix { partner, .. } => self.emoji[*partner].order,
            Item::Emoji(_) | Item::Kao(_) => usize::MAX,
        });
        let title = format!("{base_glyph}  + …");
        vec![Section::new(&title, SectionKind::Mix, mixes)]
    }

    fn browsed_sections(&self, tab: &str, state: &State, now: f64) -> Vec<Section> {
        let frequent = || Section::of_emoji(FREQUENT_TITLE, self.frequent(state, now));
        if tab == "frequent" {
            return vec![frequent()];
        }
        let mut sections = if tab == "all" {
            vec![frequent()]
        } else {
            Vec::new()
        };
        for group in GROUPS
            .iter()
            .filter(|group| tab == "all" || tab == group.id)
        {
            let members =
                (0..self.emoji.len()).filter(|&index| self.emoji[index].group == group.id);
            sections.push(Section::of_emoji(group.title, members));
        }
        sections
    }

    #[must_use]
    pub(crate) fn suggest(&self, word: &str, state: &State, now: f64) -> Vec<Suggestion> {
        let terms = words(&word.replace('_', " "));
        if terms.is_empty() {
            return Vec::new();
        }
        let mut ranked: Vec<(f64, usize, usize, usize)> = Vec::new();
        for (index, emoji) in self.emoji.iter().enumerate() {
            let Some(points) = score(emoji, &terms) else {
                continue;
            };
            let stamps = state.uses.get(&emoji.base).map_or(&[][..], Vec::as_slice);
            let used = frecency(stamps, now).min(MOST_FRECENCY_BONUS);
            ranked.push((
                points as f64 - used,
                emoji.name.chars().count(),
                emoji.order,
                index,
            ));
        }
        ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        ranked
            .into_iter()
            .take(SUGGESTIONS_OFFERED)
            .map(|(_, _, _, index)| {
                let emoji = &self.emoji[index];
                Suggestion {
                    id: emoji.base.clone(),
                    glyph: emoji.glyph(state.tone(emoji)).to_string(),
                    name: emoji.name.clone(),
                }
            })
            .collect()
    }
}
