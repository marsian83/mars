use std::fs;
use std::io;

use mars_store_catalog::AurBuild;
use mars_store_catalog::Source;
use mars_store_catalog::VariantFix;
use mars_store_catalog::aur_build_of;
use mars_store_catalog::is_generic_homepage;
use mars_store_catalog::is_variant;
use mars_store_catalog::normalized_homepage;
use mars_store_catalog::package_matches_app;
use mars_store_catalog::stripped_name;
use toml_edit::DocumentMut;

use super::rpc::AurRecord;

const CURATED_FILE: &str = "store/curated.toml";
const LINK_TABLE: &str = "link";

#[derive(Clone, Copy, Debug)]
pub(crate) struct AppLink<'a> {
    pub(crate) id: &'a str,
    pub(crate) name: &'a str,
    pub(crate) package: &'a str,
    pub(crate) source: Source,
    pub(crate) homepage: Option<&'a str>,
    pub(crate) fixes: &'a [VariantFix<'a>],
    pub(crate) bare: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Variant {
    pub(crate) package: String,
    pub(crate) source: Source,
    pub(crate) record: Option<AurRecord>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Offer {
    pub(crate) pick: Option<Variant>,
    pub(crate) others: Vec<Variant>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct CuratedLinks {
    links: Vec<CuratedLink>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CuratedLink {
    app: String,
    package: String,
}

#[must_use]
pub(crate) fn offered(
    app: &AppLink<'_>,
    records: &[AurRecord],
    curated: &CuratedLinks,
    in_repo: impl Fn(&str) -> bool,
) -> Offer {
    let own = records.iter().find(|record| record.name == app.package);
    if app.bare {
        let pick = (app.source == Source::Repo || own.is_some()).then(|| Variant {
            package: app.package.to_string(),
            source: app.source,
            record: own.cloned(),
        });
        return Offer {
            pick,
            others: Vec::new(),
        };
    }
    let linked = match app.source {
        Source::Repo => true,
        Source::Aur => own.is_some_and(|record| is_linked(app, record, curated)),
    };
    if !linked {
        return Offer::default();
    }
    let mut variants = grouped(app, records, in_repo);
    let picked = variants
        .iter()
        .enumerate()
        .filter_map(|(position, variant)| {
            let rank = install_rank(variant)?;
            Some((
                position,
                (rank, variant.package != app.package, variant.package.len()),
            ))
        })
        .min_by_key(|(_, order)| *order)
        .map(|(position, _)| position);
    let pick = picked.map(|position| variants.remove(position));
    Offer {
        pick,
        others: variants,
    }
}

#[must_use]
pub(crate) fn is_linked(app: &AppLink<'_>, record: &AurRecord, curated: &CuratedLinks) -> bool {
    if curated.names(app.id, &record.name) {
        return true;
    }
    let catalog_homepage = app
        .homepage
        .map(normalized_homepage)
        .filter(|homepage| !is_generic_homepage(homepage));
    catalog_homepage.is_some_and(|homepage| homepage == normalized_homepage(&record.url))
        && package_matches_app(&record.name, app.id, app.name)
}

fn grouped(
    app: &AppLink<'_>,
    records: &[AurRecord],
    in_repo: impl Fn(&str) -> bool,
) -> Vec<Variant> {
    let stripped = stripped_name(app.package);
    let joined = app.fixes.iter().filter_map(|fix| match fix {
        VariantFix::Joins(name) => Some(*name),
        VariantFix::Alone(_) => None,
    });
    let mut variants: Vec<Variant> = [app.package, stripped.as_str()]
        .into_iter()
        .chain(joined)
        .filter(|name| in_repo(name))
        .map(|name| Variant {
            package: name.to_string(),
            source: Source::Repo,
            record: None,
        })
        .collect();
    let joins = |name: &str| app.fixes.contains(&VariantFix::Joins(name));
    let alone = |name: &str| app.fixes.contains(&VariantFix::Alone(name));
    let aur = records.iter().filter(|record| {
        record.name == app.package
            || joins(&record.name)
            || (is_variant(&record.name, &record.provides, &stripped) && !alone(&record.name))
    });
    variants.extend(aur.map(|record| Variant {
        package: record.name.clone(),
        source: Source::Aur,
        record: Some(record.clone()),
    }));
    variants.sort_by(|left, right| left.package.cmp(&right.package));
    variants.dedup_by(|later, earlier| later.package == earlier.package);
    variants
}

fn install_rank(variant: &Variant) -> Option<u8> {
    match (variant.source, aur_build_of(&variant.package)) {
        (Source::Repo, _) => Some(0),
        (Source::Aur, AurBuild::Binary) => Some(1),
        (Source::Aur, AurBuild::Source) => Some(2),
        (Source::Aur, AurBuild::Git) => None,
    }
}

impl CuratedLinks {
    #[must_use]
    pub(crate) fn read() -> CuratedLinks {
        let path = mars_prefix::share().join(CURATED_FILE);
        match fs::read_to_string(&path) {
            Ok(text) => CuratedLinks::parsed(&text).unwrap_or_else(|error| {
                log::warn!("reading {}: {error}", path.display());
                CuratedLinks::default()
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => CuratedLinks::default(),
            Err(error) => {
                log::warn!("reading {}: {error}", path.display());
                CuratedLinks::default()
            }
        }
    }

    fn parsed(text: &str) -> Result<CuratedLinks, toml_edit::TomlError> {
        let document: DocumentMut = text.parse()?;
        let links = document
            .get(LINK_TABLE)
            .and_then(|item| item.as_array_of_tables())
            .into_iter()
            .flatten()
            .filter_map(|table| {
                Some(CuratedLink {
                    app: table.get("app")?.as_str()?.to_string(),
                    package: table.get("package")?.as_str()?.to_string(),
                })
            })
            .collect();
        Ok(CuratedLinks { links })
    }

    fn names(&self, app: &str, package: &str) -> bool {
        self.links
            .iter()
            .any(|link| link.app == app && link.package == package)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(name: &str, url: &str, provides: &[&str]) -> AurRecord {
        AurRecord {
            name: name.to_string(),
            base: name.to_string(),
            version: "1.0-1".to_string(),
            url: url.to_string(),
            maintainer: Some("someone".to_string()),
            out_of_date: false,
            votes: 10,
            provides: provides.iter().map(|entry| (*entry).to_string()).collect(),
            build_tools: Vec::new(),
        }
    }

    fn localsend(package: &'static str, source: Source) -> AppLink<'static> {
        AppLink {
            id: "org.localsend.localsend_app",
            name: "LocalSend",
            package,
            source,
            homepage: Some("localsend.org"),
            fixes: &[],
            bare: false,
        }
    }

    fn names(variants: &[Variant]) -> Vec<&str> {
        variants
            .iter()
            .map(|variant| variant.package.as_str())
            .collect()
    }

    #[test]
    fn an_aur_link_holds_when_the_live_homepage_and_name_match() {
        let app = localsend("localsend-bin", Source::Aur);
        let none = CuratedLinks::default();
        assert!(is_linked(
            &app,
            &record("localsend-bin", "https://www.localsend.org/", &[]),
            &none
        ));
        assert!(!is_linked(
            &app,
            &record("localsend-bin", "https://evil.example", &[]),
            &none
        ));
        assert!(!is_linked(
            &app,
            &record("sendlocal", "https://localsend.org", &[]),
            &none
        ));
    }

    #[test]
    fn a_generic_homepage_never_links_but_the_machines_curated_file_does() {
        let mut app = localsend("localsend-bin", Source::Aur);
        app.homepage = Some("github.com");
        let moved = record("localsend-bin", "https://github.com", &[]);
        assert!(!is_linked(&app, &moved, &CuratedLinks::default()));
        let curated = CuratedLinks::parsed(
            "[[link]]\napp = \"org.localsend.localsend_app\"\npackage = \"localsend-bin\"\n",
        )
        .unwrap();
        assert!(is_linked(&app, &moved, &curated));
    }

    #[test]
    fn a_failed_recheck_offers_nothing() {
        let app = localsend("localsend-bin", Source::Aur);
        let records = [record("localsend-bin", "https://elsewhere.example", &[])];
        let offer = offered(&app, &records, &CuratedLinks::default(), |_| false);
        assert_eq!(offer, Offer::default());
    }

    #[test]
    fn install_picks_repo_then_ready_made_then_source_and_never_git() {
        let records = [
            record("localsend-bin", "https://localsend.org", &["localsend"]),
            record("localsend-git", "", &["localsend"]),
            record("localsend", "https://localsend.org", &[]),
            record("localsend-cli", "", &["localsend"]),
        ];
        let none = CuratedLinks::default();
        let repo = offered(
            &localsend("localsend", Source::Repo),
            &records,
            &none,
            |name| name == "localsend",
        );
        assert_eq!(
            repo.pick.as_ref().map(|pick| pick.source),
            Some(Source::Repo)
        );
        assert_eq!(names(&repo.others), ["localsend-bin", "localsend-git"]);
        let aur = offered(
            &localsend("localsend-bin", Source::Aur),
            &records,
            &none,
            |_| false,
        );
        assert_eq!(
            aur.pick.map(|pick| pick.package).as_deref(),
            Some("localsend-bin")
        );
        assert_eq!(names(&aur.others), ["localsend", "localsend-git"]);
        let git_only = [record("localsend-git", "", &["localsend"])];
        let mut app = localsend("localsend", Source::Repo);
        app.package = "localsend-git";
        assert_eq!(offered(&app, &git_only, &none, |_| false).pick, None);
    }

    #[test]
    fn a_joined_repo_package_is_offered_beside_the_pick() {
        let fixes = [VariantFix::Joins("fltk1.3")];
        let app = AppLink {
            id: "fluid",
            name: "FLUID",
            package: "fltk",
            source: Source::Repo,
            homepage: None,
            fixes: &fixes,
            bare: false,
        };
        let offer = offered(&app, &[], &CuratedLinks::default(), |name| {
            name == "fltk" || name == "fltk1.3"
        });
        assert_eq!(offer.pick.map(|pick| pick.package).as_deref(), Some("fltk"));
        assert_eq!(names(&offer.others), ["fltk1.3"]);
    }

    #[test]
    fn curated_variant_fixes_join_and_keep_out_packages() {
        let records = [
            record("localsend", "", &[]),
            record("localsend-bin", "", &["localsend"]),
            record("lsend-appimage", "", &[]),
        ];
        let fixes = [
            VariantFix::Alone("localsend-bin"),
            VariantFix::Joins("lsend-appimage"),
        ];
        let mut app = localsend("localsend", Source::Repo);
        app.fixes = &fixes;
        let offer = offered(&app, &records, &CuratedLinks::default(), |_| false);
        assert_eq!(
            offer.pick.map(|pick| pick.package).as_deref(),
            Some("localsend")
        );
        assert_eq!(names(&offer.others), ["lsend-appimage"]);
    }
}
