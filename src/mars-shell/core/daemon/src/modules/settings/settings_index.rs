use std::collections::HashMap;
use std::fs;
use std::io;
use std::iter;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use mars_textmatch::Letters;
use mars_textmatch::Text;
use mars_textmatch::Typos;
use serde::Deserialize;
use serde_json::Value;
use thiserror::Error;

use crate::hub::Hub;

const INDEX_FILE: &str = "settings-index.json";
const TITLE_WEIGHT: f64 = 1.0;
const WORDS_WEIGHT: f64 = 0.9;
const PAGE_NAME_WEIGHT: f64 = 0.6;
const LISTED: &str = "listed";

pub(in crate::modules) type IndexRead = Result<Arc<SettingsIndex>, Arc<IndexError>>;

struct LastRead {
    path: PathBuf,
    changed_at: Option<SystemTime>,
    read: IndexRead,
}

static LAST_READ: Mutex<Option<LastRead>> = Mutex::new(None);

#[derive(Deserialize)]
struct Listed {
    page: String,
    title: String,
    #[serde(default)]
    words: Vec<String>,
    #[serde(default)]
    needs: Option<String>,
}

#[derive(Debug, Error)]
pub enum IndexError {
    #[error("{}: {source}", path.display())]
    Unreadable { path: PathBuf, source: io::Error },
    #[error("{} isn't a settings index: {source}", path.display())]
    Broken {
        path: PathBuf,
        source: serde_json::Error,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Titles {
    All,
    OneWordByWordsOnly,
}

#[derive(Clone)]
pub struct SettingsLink {
    pub page: String,
    pub page_name: String,
    pub title: String,
    searched: Vec<(Text, f64)>,
    searched_by_words: Option<Vec<(Text, f64)>>,
    needs: Option<String>,
}

struct Named {
    page: String,
    page_name: String,
    title: String,
    needs: Option<String>,
}

impl SettingsLink {
    fn new(named: Named, words: &[String]) -> SettingsLink {
        let Named {
            page,
            page_name,
            title,
            needs,
        } = named;
        let title_field = (Text::new(&title), TITLE_WEIGHT);
        let word_fields: Vec<(Text, f64)> = words
            .iter()
            .map(|word| (Text::new(word), WORDS_WEIGHT))
            .collect();
        let page_name_field = (Text::new(&page_name), PAGE_NAME_WEIGHT);
        let one_word_title = mars_textmatch::split(&mars_textmatch::lower(&title)).len() == 1;
        let searched_by_words = one_word_title.then(|| word_fields.clone());
        let searched = iter::once(title_field)
            .chain(word_fields)
            .chain(iter::once(page_name_field))
            .collect();
        SettingsLink {
            page,
            page_name,
            title,
            searched,
            searched_by_words,
            needs,
        }
    }

    #[must_use]
    pub fn listed_on(&self, hub: &Hub) -> bool {
        let Some(topic) = &self.needs else {
            return true;
        };
        hub.get(topic)
            .and_then(|state| state.get(LISTED).and_then(Value::as_bool))
            .unwrap_or(false)
    }

    fn fields(&self, titles: Titles) -> &[(Text, f64)] {
        match (titles, &self.searched_by_words) {
            (Titles::OneWordByWordsOnly, Some(by_words)) => by_words,
            _ => &self.searched,
        }
    }

    #[must_use]
    pub fn row(&self) -> Option<&str> {
        (self.title != self.page_name).then_some(self.title.as_str())
    }
}

pub struct Match<'index> {
    pub link: &'index SettingsLink,
    pub score: f64,
}

#[derive(Default)]
pub struct SettingsIndex {
    links: Vec<SettingsLink>,
}

impl SettingsIndex {
    pub fn current() -> IndexRead {
        let path = mars_prefix::share().join(INDEX_FILE);
        let changed_at = fs::metadata(&path).and_then(|file| file.modified()).ok();
        let mut last_read = LAST_READ.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(last) = last_read
            .as_ref()
            .filter(|last| last.path == path && last.changed_at == changed_at)
        {
            return last.read.clone();
        }
        let read = SettingsIndex::read(&path).map(Arc::new).map_err(|error| {
            log::warn!("settings index: {error}");
            Arc::new(error)
        });
        *last_read = Some(LastRead {
            path,
            changed_at,
            read: read.clone(),
        });
        read
    }

    fn read(path: &Path) -> Result<SettingsIndex, IndexError> {
        let text = fs::read_to_string(path).map_err(|source| IndexError::Unreadable {
            path: path.to_path_buf(),
            source,
        })?;
        SettingsIndex::parse(&text).map_err(|source| IndexError::Broken {
            path: path.to_path_buf(),
            source,
        })
    }

    pub fn parse(text: &str) -> Result<SettingsIndex, serde_json::Error> {
        Ok(SettingsIndex::from_listed(serde_json::from_str(text)?))
    }

    fn from_listed(listed: Vec<Listed>) -> SettingsIndex {
        let mut pages: HashMap<String, (String, Option<String>)> = HashMap::new();
        let mut links = Vec::with_capacity(listed.len());
        for Listed {
            page,
            title,
            words,
            needs,
        } in listed
        {
            let (page_name, needs) = pages
                .entry(page.clone())
                .or_insert_with(|| (title.clone(), needs))
                .clone();
            let named = Named {
                page,
                page_name,
                title,
                needs,
            };
            links.push(SettingsLink::new(named, &words));
        }
        SettingsIndex { links }
    }

    #[must_use]
    pub fn matches(
        &self,
        words: &[String],
        typos: Typos,
        titles: Titles,
        listed: impl Fn(&SettingsLink) -> bool,
    ) -> Vec<Match<'_>> {
        let mut found: Vec<Match> = self
            .links
            .iter()
            .filter(|&link| listed(link))
            .filter_map(|link| {
                mars_textmatch::best(words, link.fields(titles), Letters::Adjacent, typos)
                    .map(|score| Match { link, score })
            })
            .collect();
        found.sort_by(|a, b| {
            let is_a_row = |found: &Match| found.link.row().is_some();
            b.score
                .total_cmp(&a.score)
                .then_with(|| is_a_row(a).cmp(&is_a_row(b)))
        });
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(page: &str, title: &str, words: &[&str]) -> Listed {
        Listed {
            page: page.into(),
            title: title.into(),
            words: words.iter().map(|word| (*word).to_string()).collect(),
            needs: None,
        }
    }

    fn index() -> SettingsIndex {
        SettingsIndex::from_listed(vec![
            listed("windows", "Windows", &["tiling"]),
            listed("windows", "Focus follows pointer", &["hover focus"]),
            listed("region", "Date & Language", &[]),
            listed("region", "Time zone", &["timezone", "clock"]),
        ])
    }

    fn words(query: &str) -> Vec<String> {
        query.split_whitespace().map(String::from).collect()
    }

    fn titles(index: &SettingsIndex, query: &str, typos: Typos) -> Vec<String> {
        index
            .matches(&words(query), typos, Titles::All, |_| true)
            .iter()
            .map(|found| found.link.title.clone())
            .collect()
    }

    #[test]
    fn the_first_entry_of_a_page_names_the_page_and_opens_no_row() {
        let index = index();
        let zone = &index.links[3];
        assert_eq!(zone.page_name, "Date & Language");
        assert_eq!(zone.row(), Some("Time zone"));
        assert_eq!(index.links[2].row(), None);
    }

    #[test]
    fn a_word_people_type_finds_its_row() {
        assert_eq!(
            titles(&index(), "timezone", Typos::Refused),
            vec!["Time zone"]
        );
        assert_eq!(
            titles(&index(), "hover", Typos::Refused),
            vec!["Focus follows pointer"]
        );
    }

    #[test]
    fn a_page_name_finds_the_page_before_its_rows() {
        assert_eq!(
            titles(&index(), "windows", Typos::Refused),
            vec!["Windows", "Focus follows pointer"]
        );
    }

    #[test]
    fn a_page_comes_before_a_row_of_another_page_with_the_same_title() {
        let index = SettingsIndex::from_listed(vec![
            listed("theme", "Theme", &[]),
            listed("theme", "Apps", &[]),
            listed("apps", "Apps", &[]),
        ]);
        let found = index.matches(&words("apps"), Typos::Refused, Titles::All, |_| true);
        let pages: Vec<&str> = found.iter().map(|found| found.link.page.as_str()).collect();
        assert_eq!(pages, ["apps", "theme"]);
    }

    #[test]
    fn typing_the_name_of_a_page_leads_to_that_page() {
        let shipped = include_str!("../../../../../ui/qml/settings/index.json");
        let index = SettingsIndex::parse(shipped).unwrap();
        for page in index.links.iter().filter(|link| link.row().is_none()) {
            let query = words(&page.title.to_lowercase());
            let found = index.matches(&query, Typos::Forgiven, Titles::All, |_| true);
            assert_eq!(found[0].link.page, page.page, "{}", page.title);
        }
    }

    #[test]
    fn a_typo_in_a_title_is_forgiven_only_when_asked() {
        assert!(titles(&index(), "pointre", Typos::Refused).is_empty());
        assert_eq!(
            titles(&index(), "pointre", Typos::Forgiven),
            vec!["Focus follows pointer"]
        );
    }

    #[test]
    fn every_row_of_a_page_carries_the_need_of_its_first_entry() {
        let index = SettingsIndex::parse(
            r#"[{"page": "fingerprint", "title": "Fingerprint", "needs": "fingerprint.reader"},
                {"page": "fingerprint", "title": "Add a fingerprint"},
                {"page": "windows", "title": "Windows"}]"#,
        )
        .unwrap();
        let needs: Vec<Option<&str>> = index
            .links
            .iter()
            .map(|link| link.needs.as_deref())
            .collect();
        assert_eq!(
            needs,
            vec![Some("fingerprint.reader"), Some("fingerprint.reader"), None]
        );
    }

    #[test]
    fn a_one_word_title_matches_only_by_its_words_when_asked() {
        let index = SettingsIndex::from_listed(vec![
            listed("terminal", "Terminal", &["shell"]),
            listed("windows", "Windows", &[]),
            listed("windows", "Blur", &["frosted glass"]),
            listed("windows", "Focus follows pointer", &[]),
        ]);
        let found = |query: &str| -> Vec<String> {
            index
                .matches(
                    &words(query),
                    Typos::Refused,
                    Titles::OneWordByWordsOnly,
                    |_| true,
                )
                .iter()
                .map(|found| found.link.title.clone())
                .collect()
        };
        assert!(found("terminal").is_empty());
        assert_eq!(found("shell"), vec!["Terminal"]);
        assert!(found("blur").is_empty());
        assert_eq!(found("frosted"), vec!["Blur"]);
        assert_eq!(found("focus"), vec!["Focus follows pointer"]);
    }
}
