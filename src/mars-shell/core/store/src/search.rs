use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

use mars_store_catalog::AppIndex;
use mars_store_catalog::Catalog;
use mars_store_catalog::CatalogError;
use mars_store_catalog::Popularity;
use mars_store_catalog::Source;
use mars_textmatch::Letters;
use mars_textmatch::Text;
use mars_textmatch::Typos;
use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::UnboundedSender;

use crate::aur::vaur;
use crate::aur::vaur::Filter;
use crate::live::Live;

pub(crate) const MAX_APPS: usize = 60;
pub(crate) const MAX_PACKAGES: usize = 60;
const CHECK_SUPERSEDED_EVERY: usize = 512;
const PAUSE_BEFORE_LOOKUP: Duration = Duration::from_millis(300);

pub(crate) struct Query {
    pub(crate) generation: u64,
    pub(crate) text: String,
    pub(crate) filter: Filter,
    pub(crate) catalog: Arc<Catalog>,
    pub(crate) live: Arc<Live>,
}

#[derive(Clone)]
pub(crate) struct Found {
    pub(crate) catalog: Arc<Catalog>,
    pub(crate) generation: u64,
    pub(crate) text: String,
    pub(crate) apps: Vec<(AppIndex, f64)>,
    pub(crate) packages: Vec<(String, f64)>,
    pub(crate) more: bool,
    reviews: Reviews,
}

#[derive(Clone)]
enum Reviews {
    Off,
    Pending,
    Matched(HashSet<String>),
    Unavailable,
}

pub(crate) struct Searcher {
    queries: UnboundedSender<Query>,
    latest: Arc<AtomicU64>,
}

struct Hit<T> {
    score: f64,
    popularity: Popularity,
    item: T,
}

impl Searcher {
    pub(crate) fn started(found: impl Fn(Found) + Send + 'static) -> Searcher {
        let (queries, asked) = mpsc::unbounded_channel();
        let latest = Arc::new(AtomicU64::new(0));
        let watched = Arc::clone(&latest);
        thread::Builder::new()
            .name("search".to_string())
            .spawn(move || answer_until_dropped(asked, &watched, &found))
            .expect("the process can start one search thread");
        Searcher { queries, latest }
    }

    pub(crate) fn ask(&self, query: Query) {
        self.latest.store(query.generation, Ordering::Relaxed);
        self.queries
            .send(query)
            .expect("the search thread runs until its Searcher drops");
    }
}

fn answer_until_dropped(
    mut asked: UnboundedReceiver<Query>,
    latest: &AtomicU64,
    found: &impl Fn(Found),
) {
    let mut runtime = None;
    let mut next = None;
    while let Some(mut query) = next.take().or_else(|| asked.blocking_recv()) {
        while let Ok(newer) = asked.try_recv() {
            query = newer;
        }
        let mut result = match searched(&query, latest) {
            Ok(Some(result)) => result,
            Ok(None) => continue,
            Err(error) => {
                log::warn!("searching for {:?}: {error}", query.text);
                continue;
            }
        };
        if query.filter == Filter::All {
            found(result);
            continue;
        }
        let runtime = runtime.get_or_insert_with(|| {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
        });
        match runtime {
            Ok(runtime) => next = runtime.block_on(checked(&query, &mut result, &mut asked, found)),
            Err(error) => {
                log::warn!("starting the VAUR filter: {error}");
                result.reviews = Reviews::Unavailable;
            }
        }
        if next.is_none() && !asked.is_closed() {
            found(result);
        }
    }
}

async fn checked(
    query: &Query,
    result: &mut Found,
    asked: &mut UnboundedReceiver<Query>,
    found: &impl Fn(Found),
) -> Option<Query> {
    let Ok(names) = result.aur_names(query) else {
        result.reviews = Reviews::Unavailable;
        return None;
    };
    if names.is_empty() {
        result.reviews = Reviews::Matched(HashSet::new());
        return None;
    }
    let mut pending = result.clone();
    pending.reviews = Reviews::Pending;
    found(pending);
    let lookup = async {
        tokio::time::sleep(PAUSE_BEFORE_LOOKUP).await;
        vaur::matching(&names).await
    };
    tokio::select! {
        newer = asked.recv() => newer,
        matches = lookup => {
            result.reviews = matches.map_or(Reviews::Unavailable, Reviews::Matched);
            None
        }
    }
}

impl Found {
    fn aur_names<'a>(&'a self, query: &'a Query) -> Result<Vec<&'a str>, CatalogError> {
        let mut names = Vec::new();
        for &(index, _) in &self.apps {
            let app = query.catalog.app(index)?;
            if app.source == Source::Aur {
                names.push(app.package);
            }
        }
        for (name, _) in &self.packages {
            if query.live.packages.available(name).is_none() {
                names.push(name);
            }
        }
        names.sort_unstable();
        names.dedup();
        Ok(names)
    }

    pub(crate) fn filter(&self) -> Filter {
        if matches!(self.reviews, Reviews::Off) {
            Filter::All
        } else {
            Filter::Vaur
        }
    }

    pub(crate) fn include(&self, row: &mut Value) -> bool {
        if self.filter() == Filter::All || row["source"] != "aur" {
            return true;
        }
        let Reviews::Matched(names) = &self.reviews else {
            return false;
        };
        if row["package"]
            .as_str()
            .is_some_and(|name| names.contains(name))
        {
            row["vaur_match"] = json!(true);
            return true;
        }
        false
    }

    pub(crate) fn note_reviews(&self, results: &mut Value) {
        if self.filter() == Filter::All {
            return;
        }
        results["vaur"] = json!(true);
        match self.reviews {
            Reviews::Pending => results["vaur_pending"] = json!(true),
            Reviews::Unavailable => {
                results["vaur_error"] = json!(
                    "Couldn't check AUR packages against VAUR. Only repository results are shown."
                );
            }
            Reviews::Matched(_) | Reviews::Off => {}
        }
    }
}

fn searched(query: &Query, latest: &AtomicU64) -> Result<Option<Found>, CatalogError> {
    let words: Vec<String> = mars_textmatch::split(&mars_textmatch::lower(&query.text))
        .into_iter()
        .map(String::from)
        .collect();
    let superseded = || latest.load(Ordering::Relaxed) != query.generation;
    let Some(mut apps) = app_hits(&query.catalog, &words, &superseded)? else {
        return Ok(None);
    };
    let mut app_packages = HashSet::new();
    for hit in &apps {
        app_packages.insert(query.catalog.app(hit.item)?.package);
    }
    let Some(mut packages) = package_hits(query, &words, &app_packages, &superseded)? else {
        return Ok(None);
    };
    let more = apps.len() > MAX_APPS || packages.len() > MAX_PACKAGES;
    ranked(&mut apps, MAX_APPS);
    ranked(&mut packages, MAX_PACKAGES);
    Ok(Some(Found {
        catalog: Arc::clone(&query.catalog),
        reviews: Reviews::Off,
        generation: query.generation,
        text: query.text.clone(),
        apps: apps.into_iter().map(|hit| (hit.item, hit.score)).collect(),
        packages: packages
            .into_iter()
            .map(|hit| (hit.item.to_string(), hit.score))
            .collect(),
        more,
    }))
}

fn app_hits(
    catalog: &Catalog,
    words: &[String],
    superseded: &impl Fn() -> bool,
) -> Result<Option<Vec<Hit<AppIndex>>>, CatalogError> {
    let mut hits = Vec::new();
    for (scanned, index) in catalog.app_indexes().enumerate() {
        if scanned % CHECK_SUPERSEDED_EVERY == 0 && superseded() {
            return Ok(None);
        }
        let Some(score) = score_of(words, catalog.search_text(index)?) else {
            continue;
        };
        let popularity = catalog.app(index)?.popularity;
        hits.push(Hit {
            score,
            popularity,
            item: index,
        });
    }
    Ok(Some(hits))
}

fn package_hits<'query>(
    query: &'query Query,
    words: &[String],
    app_packages: &HashSet<&str>,
    superseded: &impl Fn() -> bool,
) -> Result<Option<Vec<Hit<&'query str>>>, CatalogError> {
    let mut hits = Vec::new();
    for (scanned, package) in query.catalog.aur_packages().enumerate() {
        if scanned % CHECK_SUPERSEDED_EVERY == 0 && superseded() {
            return Ok(None);
        }
        let package = package?;
        if app_packages.contains(package.name) {
            continue;
        }
        let Some(score) = score_of(words, package.name) else {
            continue;
        };
        hits.push(Hit {
            score,
            popularity: package.popularity,
            item: package.name,
        });
    }
    for (scanned, package) in query.live.packages.all_available().enumerate() {
        if scanned % CHECK_SUPERSEDED_EVERY == 0 && superseded() {
            return Ok(None);
        }
        if app_packages.contains(package.name) {
            continue;
        }
        let Some(score) = score_of(words, package.name) else {
            continue;
        };
        hits.push(Hit {
            score,
            popularity: query.catalog.popularity(package.name)?.unwrap_or_default(),
            item: package.name,
        });
    }
    Ok(Some(hits))
}

fn score_of(words: &[String], text: &str) -> Option<f64> {
    let fields = [(Text::new(text), 1.0)];
    mars_textmatch::best(words, &fields, Letters::Adjacent, Typos::Forgiven)
}

fn ranked<T>(hits: &mut Vec<Hit<T>>, keep: usize) {
    hits.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then(b.popularity.cmp(&a.popularity))
    });
    hits.truncate(keep);
}
