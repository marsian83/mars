use std::env;
use std::fs;
use std::process;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering;
use std::time::SystemTime;

use mars_store_catalog::App;
use mars_store_catalog::AppEntry;
use mars_store_catalog::Categories;
use mars_store_catalog::Contents;
use mars_store_catalog::Link;
use mars_store_catalog::Popularity;
use mars_store_catalog::Today;

use super::*;
use crate::aur::AurFound;
use crate::firmware::FirmwareWaiting;
use crate::installed::WaitingAurApp;
use crate::pacman::PackageDbs;

const WEATHER_DESC: &str =
    "%NAME%\nmars-ext-weather\n\n%VERSION%\n1.0-1\n\n%DESC%\nThe forecast\n\n";

static CATALOGS_MADE: AtomicU32 = AtomicU32::new(0);

fn empty_catalog() -> Catalog {
    catalog_of(Vec::new())
}

fn catalog_of(apps: Vec<AppEntry<'_>>) -> Catalog {
    let contents = Contents {
        built: SystemTime::now(),
        apps,
        today: Today::default(),
        aur: Vec::new(),
        popularity: Vec::new(),
    };
    let made = CATALOGS_MADE.fetch_add(1, Ordering::Relaxed);
    let path = env::temp_dir().join(format!("mars-store-pages-{}-{made}.mcat", process::id()));
    fs::write(&path, mars_store_catalog::write(&contents).unwrap()).unwrap();
    let catalog = Catalog::open(&path).unwrap();
    fs::remove_file(&path).unwrap();
    catalog
}

fn notekeep() -> AppEntry<'static> {
    AppEntry {
        app: App {
            id: "org.example.Notekeep",
            name: "Notekeep",
            summary: "Notes",
            package: "notekeep",
            icon: None,
            popularity: Popularity::default(),
            categories: Categories::default(),
            source: Source::Repo,
            link: Link::Id,
            kind: Kind::Rich,
            full_page: true,
            brand: None,
        },
        search: "notekeep",
        details: Details::default(),
    }
}

#[test]
fn a_package_from_mars_repo_says_mars_and_is_listed_as_an_extension() {
    let catalog = empty_catalog();
    let live = Live {
        packages: PackageDbs::of_descs(&[], &[("mars-ext-weather-1.0-1", WEATHER_DESC)]),
        ..Live::default()
    };
    let icons = CachedIcons::scanned(&env::temp_dir().join("mars-store-pages-no-icons"));
    let pages = Pages {
        catalog: &catalog,
        live: &live,
        icons: &icons,
        online: true,
        aur: None,
    };
    let page = pages.app_page("pkg:mars-ext-weather").unwrap();
    assert_eq!(page["button"]["subtitle"], "Mars");
    assert_eq!(page["extension"], true);
    let extensions = pages.extensions().unwrap();
    assert_eq!(extensions.len(), 1);
    assert_eq!(extensions[0]["id"], "pkg:mars-ext-weather");
    assert_eq!(extensions[0]["extension"], true);
    assert_eq!(extensions[0]["state"], "available");
}

#[test]
fn a_package_of_an_app_shows_the_page_of_that_app_installed_or_not() {
    let catalog = catalog_of(vec![notekeep()]);
    let desc = "%NAME%\nnotekeep\n\n%VERSION%\n1.0-1\n\n";
    let icons = CachedIcons::scanned(&env::temp_dir().join("mars-store-pages-no-icons"));
    for installed in [true, false] {
        let folder = [("notekeep-1.0-1", desc)];
        let live = Live {
            packages: PackageDbs::of_descs(if installed { &folder } else { &[] }, &folder),
            ..Live::default()
        };
        let pages = Pages {
            catalog: &catalog,
            live: &live,
            icons: &icons,
            online: true,
            aur: None,
        };
        let page = pages.app_page("pkg:notekeep").unwrap();
        assert_eq!(page["name"], "Notekeep", "installed: {installed}");
        assert_eq!(page["id"], "org.example.Notekeep");
    }
}

#[test]
fn the_package_row_names_the_installed_variant_the_page_shows() {
    let catalog = catalog_of(vec![notekeep()]);
    let live = Live {
        packages: PackageDbs::of_descs(
            &[(
                "notekeep-bin-1.0-1",
                "%NAME%\nnotekeep-bin\n\n%VERSION%\n1.0-1\n\n",
            )],
            &[("notekeep-1.0-1", "%NAME%\nnotekeep\n\n%VERSION%\n1.0-1\n\n")],
        ),
        ..Live::default()
    };
    let mut aur = AurLookups::started(|_| {});
    aur.landed(
        "notekeep".to_string(),
        Some(AurFound::of(vec![AurRecord {
            name: "notekeep-bin".to_string(),
            base: "notekeep-bin".to_string(),
            version: "1.0-1".to_string(),
            url: String::new(),
            maintainer: None,
            out_of_date: false,
            votes: 0,
            first_submitted: None,
            last_modified: None,
            provides: vec!["notekeep".to_string()],
            build_tools: Vec::new(),
        }])),
    );
    let icons = CachedIcons::scanned(&env::temp_dir().join("mars-store-pages-no-icons"));
    let pages = Pages {
        catalog: &catalog,
        live: &live,
        icons: &icons,
        online: true,
        aur: Some(&aur),
    };
    let page = pages.app_page("org.example.Notekeep").unwrap();
    assert_eq!(page["package"], "notekeep-bin");
    let rows = page["info"].as_array().unwrap();
    let named = rows.iter().find(|row| row["label"] == "Package").unwrap();
    assert_eq!(named["value"], "notekeep-bin");
}

#[test]
fn a_repo_package_says_when_it_was_built_and_one_without_a_date_says_nothing() {
    let catalog = empty_catalog();
    let dated = "%NAME%\nmars-ext-clock\n\n%VERSION%\n1.0-1\n\n%BUILDDATE%\n1765022400\n\n";
    let live = Live {
        packages: PackageDbs::of_descs(
            &[],
            &[
                ("mars-ext-weather-1.0-1", WEATHER_DESC),
                ("mars-ext-clock-1.0-1", dated),
            ],
        ),
        ..Live::default()
    };
    let icons = CachedIcons::scanned(&env::temp_dir().join("mars-store-pages-no-icons"));
    let pages = Pages {
        catalog: &catalog,
        live: &live,
        icons: &icons,
        online: true,
        aur: None,
    };
    let updated = |id: &str| {
        pages.app_page(id).unwrap()["info"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["label"] == "Updated")
            .cloned()
    };
    let row = updated("pkg:mars-ext-clock").unwrap();
    assert!(row["value"].as_str().unwrap().starts_with("2025-12-0"));
    assert_eq!(row["date"], true);
    assert_eq!(updated("pkg:mars-ext-weather"), None);
}

#[test]
fn waiting_firmware_is_in_the_installed_summary_but_not_in_update_all() {
    let catalog = empty_catalog();
    let live = Live::default();
    let icons = CachedIcons::scanned(&env::temp_dir().join("mars-store-pages-no-icons"));
    let pages = Pages {
        catalog: &catalog,
        live: &live,
        icons: &icons,
        online: true,
        aur: None,
    };
    let firmware = FirmwareWaiting {
        count: 1,
        bytes: 18_000_000,
        restart: true,
        ..FirmwareWaiting::default()
    };
    let page = pages.installed(&firmware, &[]).unwrap();
    assert_eq!(page.state["summary"], "1 update · 18 MB · restart needed");
    assert_eq!(page.state["updates"]["count"], 0);
    let nothing = pages.installed(&FirmwareWaiting::default(), &[]).unwrap();
    assert_eq!(nothing.state["summary"], "Up to date");
}

#[test]
fn aur_updates_are_app_updates_after_the_repo_ones_with_their_marks() {
    let catalog = empty_catalog();
    let tool = |name: &str, version: &str| format!("%NAME%\n{name}\n\n%VERSION%\n{version}\n\n");
    let installed = [
        ("mars-ext-weather-0.9-1", tool("mars-ext-weather", "0.9-1")),
        ("tidechart-0.9.2-1", tool("tidechart", "0.9.2-1")),
        ("notekeep-bin-2.4.0-1", tool("notekeep-bin", "2.4.0-1")),
    ];
    let installed: Vec<(&str, &str)> = installed
        .iter()
        .map(|(folder, desc)| (*folder, desc.as_str()))
        .collect();
    let live = Live {
        packages: PackageDbs::of_descs(&installed, &[("mars-ext-weather-1.0-1", WEATHER_DESC)]),
        ..Live::default()
    };
    let icons = CachedIcons::scanned(&env::temp_dir().join("mars-store-pages-no-icons"));
    let pages = Pages {
        catalog: &catalog,
        live: &live,
        icons: &icons,
        online: true,
        aur: None,
    };
    let waiting = |package: &str, to: &str, mark: Option<&str>| WaitingAurApp {
        base: package.to_string(),
        packages: vec![package.to_string()],
        to: to.to_string(),
        mark: mark.map(String::from),
        unread: false,
    };
    let mut aur = [
        waiting("tidechart", "0.9.3-1", Some("New install script")),
        waiting("notekeep-bin", "2.4.1-1", None),
        waiting("removed-since", "2-1", None),
    ];
    let page = pages.installed(&FirmwareWaiting::default(), &aur).unwrap();
    let updates = &page.state["updates"];
    assert_eq!(updates["count"], 3);
    assert_eq!(updates["apps"], 3);
    assert_eq!(updates["aur"], 2);
    assert_eq!(page.state["summary"], "3 updates · no restart needed");
    let ids: Vec<&str> = page
        .rows
        .iter()
        .take(3)
        .map(|row| row["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        ["pkg:mars-ext-weather", "pkg:notekeep-bin", "pkg:tidechart"]
    );
    assert!(page.rows[0].get("aur").is_none());
    assert!(page.rows[1]["mark"].is_null());
    assert_eq!(page.rows[2]["aur"], true);
    assert_eq!(page.rows[2]["to"], "0.9.3-1");
    assert_eq!(page.rows[2]["version"], "0.9.2-1");
    assert_eq!(page.rows[2]["mark"], "New install script");
    aur[0].unread = true;
    let page = pages.installed(&FirmwareWaiting::default(), &aur).unwrap();
    assert_eq!(page.state["updates"]["count"], 2);
}
