use std::cmp::Ordering;
use std::cmp::Reverse;
use std::time::Duration;
use std::time::SystemTime;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use mars_pacman::vercmp;
use mars_store_catalog::App;
use mars_store_catalog::AppIndex;
use mars_store_catalog::AurBuild;
use mars_store_catalog::AurPackage;
use mars_store_catalog::Brand;
use mars_store_catalog::Catalog;
use mars_store_catalog::CatalogError;
use mars_store_catalog::Category;
use mars_store_catalog::Details;
use mars_store_catalog::Kind;
use mars_store_catalog::Recent;
use mars_store_catalog::Source;
use mars_store_catalog::aur_build_of;
use mars_store_catalog::short_homepage;
use mars_store_catalog::version_suffix;
use serde_json::Value;
use serde_json::json;

use crate::aur::AppLink;
use crate::aur::AurLookups;
use crate::aur::AurRecord;
use crate::aur::BuildTime;
use crate::aur::Lookup;
use crate::aur::Offer;
use crate::aur::Variant;
use crate::aur::build_time;
use crate::aur::offered;
use crate::cached_icons::CachedIcons;
use crate::live::Live;
use crate::pacman::PackageState;
use mars_ext::util::is_extension_package;

pub(crate) const PACKAGE_ID_PREFIX: &str = "pkg:";
const TODAY_RECENT_ROWS: usize = 6;
const OFFLINE_REASON: &str = "Can't install while offline";
const CHECKING_REASON: &str = "Checking the AUR…";
const UNREACHABLE_REASON: &str = "Can't reach the AUR right now";
const MARS_REPO: &str = "mars";
const MARS_REPO_LABEL: &str = "Mars";
const ARCH_REPO_LABEL: &str = "Arch Linux";

pub(crate) struct Pages<'a> {
    pub(crate) catalog: &'a Catalog,
    pub(crate) live: &'a Live,
    pub(crate) icons: &'a CachedIcons,
    pub(crate) online: bool,
    pub(crate) aur: Option<&'a AurLookups>,
}

#[expect(
    clippy::large_enum_variant,
    reason = "made once per publish and matched at once; boxing only adds an allocation"
)]
enum LiveOffer {
    Loading,
    Failed,
    Done {
        offer: Offer,
        time: Option<BuildTime>,
    },
}

#[expect(
    clippy::large_enum_variant,
    reason = "made once per publish and matched at once; boxing only adds an allocation"
)]
pub(crate) enum InstallPick {
    Checking,
    Unreachable,
    Refused,
    Picked(Variant),
}

struct Shown<'p> {
    package: &'p str,
    source: Source,
    record: Option<&'p AurRecord>,
}

struct Head<'a> {
    id: &'a str,
    name: &'a str,
    summary: &'a str,
    icon: String,
    brand: Value,
    kind: Kind,
    package: &'a str,
    source: Source,
}

pub(crate) fn app_shown_for(catalog: &Catalog, id: &str) -> Result<Option<AppIndex>, CatalogError> {
    let Some(package) = id.strip_prefix(PACKAGE_ID_PREFIX) else {
        return catalog.find_app(id);
    };
    for index in catalog.app_indexes() {
        if catalog.app(index)?.package == package {
            return Ok(Some(index));
        }
    }
    Ok(None)
}

impl Pages<'_> {
    pub(crate) fn categories(&self) -> Result<Value, CatalogError> {
        let mut items = Vec::new();
        for category in Category::ALL {
            let chips: Vec<Value> = self
                .catalog
                .chips(category)?
                .iter()
                .map(|chip| json!({"id": chip.id, "name": chip.name}))
                .collect();
            items.push(json!({
                "id": category.id(),
                "name": category.name(),
                "glyph": glyph(category),
                "chips": chips,
            }));
        }
        Ok(json!({ "items": items }))
    }

    pub(crate) fn today(&self) -> Result<Value, CatalogError> {
        let today = self.catalog.today()?;
        let day = today.day.map(|index| self.card(index)).transpose()?;
        let week = collected(&today.week, |index| self.card(index))?;
        let mut lists = Vec::new();
        for list in &today.lists {
            let rows = collected(&list.apps, |index| self.app_row(index))?;
            lists.push(json!({"title": list.title, "rows": rows}));
        }
        let mut recent = self.recent_rows(&today.recent)?;
        recent.truncate(TODAY_RECENT_ROWS);
        Ok(json!({
            "date": local_date(self.catalog.built()),
            "day": day,
            "week": week,
            "lists": lists,
            "recent": recent,
        }))
    }

    pub(crate) fn recent(&self) -> Result<Vec<Value>, CatalogError> {
        self.recent_rows(&self.catalog.today()?.recent)
    }

    pub(crate) fn category(&self, args: &[String]) -> Result<Vec<Value>, CatalogError> {
        let Some(category) = args.first().and_then(|id| Category::from_id(id)) else {
            return Ok(Vec::new());
        };
        let apps = match args.get(1) {
            None => self.catalog.category(category)?,
            Some(chip) => self
                .catalog
                .chips(category)?
                .into_iter()
                .find(|listed| listed.id == chip)
                .map(|listed| listed.apps)
                .unwrap_or_default(),
        };
        collected(&apps, |index| self.app_row(index))
    }

    pub(crate) fn app_page(&self, id: &str) -> Result<Value, CatalogError> {
        let app = app_shown_for(self.catalog, id)?.map(|index| self.catalog.app(index));
        match self.head_of(app.transpose()?.map_or(id, |app| app.id))? {
            Some((head, details)) => self.page(&head, &details),
            None => Ok(json!({"ready": true, "id": id, "gone": true})),
        }
    }

    pub(crate) fn install_pick(&self, id: &str) -> Result<InstallPick, CatalogError> {
        let Some((head, details)) = self.head_of(id)? else {
            return Ok(InstallPick::Refused);
        };
        Ok(match self.live_offer(&head, &details) {
            LiveOffer::Loading => InstallPick::Checking,
            LiveOffer::Failed => InstallPick::Unreachable,
            LiveOffer::Done { offer, .. } => {
                offer.pick.map_or(InstallPick::Refused, InstallPick::Picked)
            }
        })
    }

    pub(crate) fn is_unlinked(&self, index: AppIndex) -> Result<bool, CatalogError> {
        let app = self.catalog.app(index)?;
        if app.source == Source::Repo {
            return Ok(false);
        }
        let Some((head, details)) = self.head_of(app.id)? else {
            return Ok(false);
        };
        let live = self.live_offer(&head, &details);
        Ok(matches!(live, LiveOffer::Done { offer, .. } if offer.pick.is_none()))
    }

    fn head_of<'p>(&'p self, id: &'p str) -> Result<Option<(Head<'p>, Details<'p>)>, CatalogError> {
        if let Some(package) = id.strip_prefix(PACKAGE_ID_PREFIX) {
            return Ok(Some((self.package_head(id, package)?, Details::default())));
        }
        let Some(index) = self.catalog.find_app(id)? else {
            return Ok(None);
        };
        let app = self.catalog.app(index)?;
        let details = self.catalog.details(index)?;
        let head = Head {
            id: app.id,
            name: app.name,
            summary: app.summary,
            icon: self.icons.url(app.icon),
            brand: brand_of(app.brand),
            kind: app.kind,
            package: app.package,
            source: app.source,
        };
        Ok(Some((head, details)))
    }

    pub(crate) fn app_row(&self, index: AppIndex) -> Result<Value, CatalogError> {
        let app = self.catalog.app(index)?;
        let mut row = json!({
            "id": app.id,
            "name": app.name,
            "summary": app.summary,
            "icon": self.icons.url(app.icon),
            "glyph": "",
            "package": app.package,
            "source": source_name(app.source),
            "extension": is_extension_package(app.package),
        });
        self.put_state(&mut row, index, &app)?;
        Ok(row)
    }

    pub(crate) fn package_row(&self, name: &str) -> Result<Value, CatalogError> {
        let aur = self.catalog.find_aur(name)?;
        let state = self.live.packages.state(name);
        let mut row = json!({
            "id": format!("{PACKAGE_ID_PREFIX}{name}"),
            "name": name,
            "summary": self.package_summary(name, aur.as_ref()),
            "icon": "",
            "glyph": "",
            "package": name,
            "source": source_name(self.package_source(name, aur.as_ref())),
            "extension": is_extension_package(name),
            "desktop": null,
        });
        put_versions(&mut row, state);
        Ok(row)
    }

    fn card(&self, index: AppIndex) -> Result<Value, CatalogError> {
        let app = self.catalog.app(index)?;
        let details = self.catalog.details(index)?;
        let shot = details
            .screenshots
            .first()
            .map(|shot| json!({"url": shot.url, "blurhash": shot.blurhash}));
        let mut card = json!({
            "app": app.id,
            "name": app.name,
            "summary": app.summary,
            "icon": self.icons.url(app.icon),
            "brand": brand_of(app.brand),
            "shot": shot,
            "extension": is_extension_package(app.package),
        });
        self.put_state(&mut card, index, &app)?;
        Ok(card)
    }

    fn opened_desktop_id<'v>(
        &'v self,
        package: &str,
        catalog_id: Option<&'v str>,
    ) -> Option<&'v str> {
        let launchers = self.live.packages.launchers(package);
        catalog_id
            .filter(|id| launchers.iter().any(|launcher| launcher == id))
            .or_else(|| launchers.first().map(String::as_str))
    }

    fn put_state(
        &self,
        value: &mut Value,
        index: AppIndex,
        app: &App<'_>,
    ) -> Result<(), CatalogError> {
        let state = self.live.packages.state(app.package);
        value["desktop"] = match state {
            PackageState::Available => Value::Null,
            PackageState::Installed { .. } | PackageState::Update { .. } => {
                let catalog_id = self.catalog.details(index)?.desktop_id;
                json!(self.opened_desktop_id(app.package, catalog_id))
            }
        };
        put_versions(value, state);
        Ok(())
    }

    fn recent_rows(&self, recent: &[Recent<'_>]) -> Result<Vec<Value>, CatalogError> {
        let mut newest_first: Vec<&Recent<'_>> = recent.iter().collect();
        newest_first.sort_by_key(|update| Reverse(update.date));
        let mut rows = Vec::new();
        for update in newest_first {
            let mut row = self.app_row(update.app)?;
            row["version"] = json!(update.version);
            row["date"] = json!(local_date(update.date));
            rows.push(row);
        }
        Ok(rows)
    }

    fn package_head<'p>(&'p self, id: &'p str, package: &'p str) -> Result<Head<'p>, CatalogError> {
        let aur = self.catalog.find_aur(package)?;
        Ok(Head {
            id,
            name: package,
            summary: self.package_summary(package, aur.as_ref()),
            icon: String::new(),
            brand: Value::Null,
            kind: Kind::Bare,
            package,
            source: self.package_source(package, aur.as_ref()),
        })
    }

    fn live_offer(&self, head: &Head<'_>, details: &Details<'_>) -> LiveOffer {
        let bare = head.id.starts_with(PACKAGE_ID_PREFIX);
        if bare && head.source == Source::Repo {
            let pick = Variant {
                package: head.package.to_string(),
                source: Source::Repo,
                record: None,
            };
            return LiveOffer::Done {
                offer: Offer {
                    pick: Some(pick),
                    others: Vec::new(),
                },
                time: None,
            };
        }
        let lookup = self
            .aur
            .map_or(Lookup::Loading, |aur| aur.lookup(head.package));
        let found = match lookup {
            Lookup::Loading => return LiveOffer::Loading,
            Lookup::Failed => return LiveOffer::Failed,
            Lookup::Done(found) => found,
        };
        let link = AppLink {
            id: head.id,
            name: head.name,
            package: head.package,
            source: head.source,
            homepage: details.homepage,
            fixes: &details.variant_fixes,
            bare,
        };
        let packages = &self.live.packages;
        let offer = offered(&link, &found.records, &found.curated, |name| {
            packages.available(name).is_some()
        });
        let time = offer.pick.as_ref().and_then(|pick| {
            let record = pick.record.as_ref()?;
            Some(build_time(
                &pick.package,
                &record.build_tools,
                &found.history,
            ))
        });
        LiveOffer::Done { offer, time }
    }

    fn shown<'p>(&self, head: &Head<'p>, live: &'p LiveOffer) -> Shown<'p> {
        let as_shown = |variant: &'p Variant| Shown {
            package: &variant.package,
            source: variant.source,
            record: variant.record.as_ref(),
        };
        let LiveOffer::Done { offer, .. } = live else {
            return Shown {
                package: head.package,
                source: head.source,
                record: None,
            };
        };
        let mut group = offer.pick.iter().chain(&offer.others);
        let installed =
            group.find(|variant| self.live.packages.installed(&variant.package).is_some());
        installed.or(offer.pick.as_ref()).map_or(
            Shown {
                package: head.package,
                source: head.source,
                record: None,
            },
            as_shown,
        )
    }

    fn page(&self, head: &Head<'_>, details: &Details<'_>) -> Result<Value, CatalogError> {
        let live = self.live_offer(head, details);
        let shown = self.shown(head, &live);
        let catalog_aur = match shown.source {
            Source::Repo => None,
            Source::Aur => self.catalog.find_aur(shown.package)?,
        };
        let packages = &self.live.packages;
        let state = packages.state(shown.package);
        let installed = packages
            .installed(shown.package)
            .map(|package| json!({"version": package.version, "size": package.installed_size}));
        let desktop = match state {
            PackageState::Available => None,
            PackageState::Installed { .. } | PackageState::Update { .. } => {
                self.opened_desktop_id(shown.package, details.desktop_id)
            }
        };
        let offered = match shown.source {
            Source::Repo => packages
                .available(shown.package)
                .map(|package| package.version),
            Source::Aur => None,
        };
        let mut page = json!({
            "ready": true,
            "id": head.id,
            "name": head.name,
            "summary": head.summary,
            "icon": head.icon,
            "brand": head.brand,
            "kind": kind_name(head.kind),
            "package": shown.package,
            "source": source_name(shown.source),
            "extension": is_extension_package(shown.package),
            "glyph": "",
            "desktop": desktop,
            "button": self.button(state, &shown, &live),
            "installed": installed,
            "removable": self.live.is_removable(shown.package),
            "part_of_mars": self.live.part_of_mars.includes(shown.package),
            "description": details.description,
            "shots": shots(details),
            "releases": releases(details, offered),
            "variants": self.variants(head, &shown, &live),
            "info": info(shown.package, details, self.updated(&shown)),
            "aur": aur_facts(&shown, catalog_aur.as_ref()),
            "live": live.name(),
        });
        put_versions(&mut page, state);
        Ok(page)
    }

    fn updated(&self, shown: &Shown<'_>) -> Option<String> {
        let seconds = match shown.source {
            Source::Repo => self
                .live
                .packages
                .available(shown.package)
                .map(|package| package.built),
            Source::Aur => shown.record.and_then(|record| record.last_modified),
        }
        .filter(|&seconds| seconds > 0)?;
        let date = local_date(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds));
        (!date.is_empty()).then_some(date)
    }

    fn package_summary<'page>(
        &'page self,
        name: &str,
        aur: Option<&AurPackage<'page>>,
    ) -> &'page str {
        self.live
            .packages
            .available(name)
            .map(|package| package.summary)
            .or(aur.map(|package| package.summary))
            .unwrap_or_default()
    }

    fn package_source(&self, name: &str, aur: Option<&AurPackage<'_>>) -> Source {
        let packages = &self.live.packages;
        if packages.available(name).is_none() && (aur.is_some() || packages.is_foreign(name)) {
            Source::Aur
        } else {
            Source::Repo
        }
    }

    fn button(&self, state: PackageState<'_>, shown: &Shown<'_>, live: &LiveOffer) -> Value {
        let time = match live {
            LiveOffer::Done { time, .. } => *time,
            LiveOffer::Loading | LiveOffer::Failed => None,
        };
        let subtitle = source_line(
            shown.package,
            shown.source,
            time,
            self.repo_label(shown.package),
        );
        if let PackageState::Installed { .. } | PackageState::Update { .. } = state {
            return json!({"label": "Open", "subtitle": subtitle, "disabled": null});
        }
        let offline = (!self.online).then_some(OFFLINE_REASON);
        let disabled = match (shown.source, live) {
            (Source::Aur, LiveOffer::Loading) => Some(CHECKING_REASON),
            (Source::Aur, LiveOffer::Failed) => offline.or(Some(UNREACHABLE_REASON)),
            (Source::Aur, LiveOffer::Done { offer, .. }) if offer.pick.is_none() => {
                return Value::Null;
            }
            (Source::Repo, _) | (Source::Aur, LiveOffer::Done { .. }) => offline,
        };
        json!({"label": "Install", "subtitle": subtitle, "disabled": disabled})
    }

    fn repo_label(&self, package: &str) -> &'static str {
        let offered_by_mars = self
            .live
            .packages
            .available(package)
            .is_some_and(|offered| offered.repo == MARS_REPO);
        if offered_by_mars || is_extension_package(package) {
            MARS_REPO_LABEL
        } else {
            ARCH_REPO_LABEL
        }
    }

    fn variants(&self, head: &Head<'_>, shown: &Shown<'_>, live: &LiveOffer) -> Vec<Value> {
        let LiveOffer::Done { offer, .. } = live else {
            return Vec::new();
        };
        offer
            .pick
            .iter()
            .chain(&offer.others)
            .filter(|variant| variant.package != shown.package)
            .map(|variant| {
                json!({
                    "package": variant.package,
                    "label": variant_label(head, variant, self.repo_label(&variant.package)),
                    "source": source_name(variant.source),
                    "installed": self.live.packages.installed(&variant.package).is_some(),
                })
            })
            .collect()
    }
}

fn collected(
    apps: &[AppIndex],
    value_of: impl Fn(AppIndex) -> Result<Value, CatalogError>,
) -> Result<Vec<Value>, CatalogError> {
    apps.iter().map(|&index| value_of(index)).collect()
}

fn put_versions(value: &mut Value, state: PackageState<'_>) {
    value["state"] = json!(state.name());
    match state {
        PackageState::Available => {}
        PackageState::Installed { version } => value["version"] = json!(version),
        PackageState::Update { version, to } => {
            value["version"] = json!(version);
            value["to"] = json!(to);
        }
    }
}

fn source_line(package: &str, source: Source, time: Option<BuildTime>, repo_label: &str) -> String {
    let known = time.or_else(|| {
        (source == Source::Aur && aur_build_of(package) == AurBuild::Binary)
            .then_some(BuildTime::ReadyMade)
    });
    match (source, known) {
        (Source::Repo, _) => repo_label.to_string(),
        (Source::Aur, Some(BuildTime::ReadyMade)) => "AUR · ready-made".to_string(),
        (Source::Aur, Some(time @ BuildTime::About(_))) => format!(
            "AUR · builds on this computer, about {} min",
            time.minutes().unwrap_or_default()
        ),
        (Source::Aur, None) => "AUR".to_string(),
    }
}

fn variant_label(head: &Head<'_>, variant: &Variant, repo_label: &str) -> String {
    if let Some(version) = version_suffix(&variant.package, head.package) {
        return format!("{} {version}", head.name);
    }
    let label = match (variant.source, aur_build_of(&variant.package)) {
        (Source::Repo, _) => repo_label,
        (Source::Aur, AurBuild::Binary) => "Ready-made",
        (Source::Aur, AurBuild::Source) => "Builds on this computer",
        (Source::Aur, AurBuild::Git) => "Development version",
    };
    label.to_string()
}

fn aur_facts(shown: &Shown<'_>, catalog: Option<&AurPackage<'_>>) -> Value {
    if let Some(record) = shown.record {
        return json!({
            "maintainer": record.maintainer,
            "out_of_date": record.out_of_date,
            "votes": record.votes,
        });
    }
    catalog.map_or(Value::Null, |package| {
        json!({"maintainer": null, "out_of_date": package.out_of_date, "votes": package.votes})
    })
}

impl LiveOffer {
    fn name(&self) -> &'static str {
        match self {
            LiveOffer::Loading => "loading",
            LiveOffer::Failed => "failed",
            LiveOffer::Done { .. } => "done",
        }
    }
}

fn shots(details: &Details<'_>) -> Vec<Value> {
    details
        .screenshots
        .iter()
        .map(|shot| {
            json!({"url": shot.url, "w": shot.width, "h": shot.height, "blurhash": shot.blurhash})
        })
        .collect()
}

fn releases(details: &Details<'_>, offered: Option<&str>) -> Vec<Value> {
    details
        .releases
        .iter()
        .filter(|release| {
            offered.is_none_or(|version| vercmp(release.version, version) != Ordering::Greater)
        })
        .map(|release| {
            json!({
                "version": release.version,
                "date": date_in(TimeZone::UTC, release.date),
                "text": release.text,
            })
        })
        .collect()
}

fn info(package: &str, details: &Details<'_>, updated: Option<String>) -> Vec<Value> {
    let mut rows = Vec::new();
    if let Some(developer) = details.developer {
        rows.push(json!({"label": "Developer", "value": developer}));
    }
    if let Some(licence) = details.licence {
        rows.push(json!({"label": "Licence", "value": licence}));
    }
    if let Some(homepage) = details.homepage {
        rows.push(json!({
            "label": "Website",
            "value": short_homepage(homepage),
            "link": link_of(homepage),
        }));
    }
    if let Some(day) = updated {
        rows.push(json!({"label": "Updated", "value": day, "date": true}));
    }
    rows.push(json!({"label": "Package", "value": package}));
    rows
}

fn link_of(homepage: &str) -> String {
    if homepage.contains("://") {
        homepage.to_string()
    } else {
        format!("https://{homepage}")
    }
}

fn brand_of(brand: Option<Brand>) -> Value {
    let hex = |[red, green, blue]: [u8; 3]| format!("#{red:02x}{green:02x}{blue:02x}");
    brand.map_or(
        Value::Null,
        |brand| json!({"light": hex(brand.light), "dark": hex(brand.dark)}),
    )
}

fn source_name(source: Source) -> &'static str {
    match source {
        Source::Repo => "repo",
        Source::Aur => "aur",
    }
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Rich => "rich",
        Kind::Bare => "bare",
    }
}

fn glyph(category: Category) -> &'static str {
    match category {
        Category::Graphics => "\u{F03D8}",
        Category::AudioVideo => "\u{F0387}",
        Category::Games => "\u{F0297}",
        Category::Office => "\u{F0219}",
        Category::Internet => "\u{F059F}",
        Category::Developer => "\u{F0174}",
        Category::Education => "\u{F0474}",
        Category::Utilities => "\u{F05B7}",
    }
}

#[cfg(test)]
mod tests;

#[must_use]
pub(crate) fn local_date(at: SystemTime) -> String {
    date_in(TimeZone::system(), at)
}

fn date_in(zone: TimeZone, at: SystemTime) -> String {
    Timestamp::try_from(at).map_or_else(
        |_| String::new(),
        |stamp| stamp.to_zoned(zone).date().to_string(),
    )
}

#[must_use]
pub(crate) fn unix_seconds(at: SystemTime) -> i64 {
    Timestamp::try_from(at).map_or(0, Timestamp::as_second)
}
