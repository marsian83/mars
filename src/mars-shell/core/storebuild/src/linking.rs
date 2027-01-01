use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::collections::HashMap;
use std::collections::HashSet;
use std::iter;
use std::time::Duration;
use std::time::SystemTime;

use mars_store_catalog::Link;
use mars_store_catalog::Source;
use mars_store_catalog::VariantFix;
use mars_store_catalog::is_generic_homepage;
use mars_store_catalog::is_variant;
use mars_store_catalog::name_key;
use mars_store_catalog::normalized_homepage;
use mars_store_catalog::package_matches_app;
use mars_store_catalog::package_name_of;
use mars_store_catalog::stripped_name;
use mars_store_catalog::version_suffix;

use crate::Inputs;
use crate::appstream::Component;
use crate::curated::CuratedTable;
use crate::curated::CuratedVariant;
use crate::curated::VariantPlace;
use crate::packages::AurPackage;
use crate::packages::RepoPackage;
use crate::written_apps::Written;

const FULL_PAGE_VOTES: u32 = 200;
const FULL_PAGE_FRESHNESS: Duration = Duration::from_hours(365 * 24);
const GIT_SUFFIX: &str = "-git";
const BUILD_SUFFIXES: [&str; 6] = ["bin", "git", "appimage", "nightly", "svn", "hg"];
const PREBUILT_SUFFIXES: [&str; 2] = ["bin", "appimage"];
const SUFFIX_MARKS: [char; 2] = ['-', '_'];
const LIBRARY_PREFIXES: [&str; 14] = [
    "lib32-", "python-", "python2-", "perl-", "ruby-", "nodejs-", "lua-", "haskell-", "php-",
    "ocaml-", "java-", "go-", "rust-", "r-",
];
const LIBRARY_SUFFIXES: [&str; 2] = ["-lib", "-libs"];
const SHARED_OBJECT_SUFFIX: &str = ".so";
const DESKTOP_FILE_SUFFIX: &str = ".desktop";

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Package<'a> {
    Repo(&'a RepoPackage),
    Aur(&'a AurPackage),
}

impl<'a> Package<'a> {
    pub(crate) fn name(self) -> &'a str {
        match self {
            Package::Repo(package) => &package.name,
            Package::Aur(package) => &package.name,
        }
    }

    pub(crate) fn source(self) -> Source {
        match self {
            Package::Repo(_) => Source::Repo,
            Package::Aur(_) => Source::Aur,
        }
    }

    fn homepage(self) -> &'a str {
        match self {
            Package::Repo(package) => &package.url,
            Package::Aur(package) => &package.url,
        }
    }

    fn popularity(self) -> f64 {
        match self {
            Package::Repo(_) => 0.0,
            Package::Aur(package) => package.popularity,
        }
    }

    fn provided(self) -> &'a [String] {
        match self {
            Package::Repo(package) => &package.provides,
            Package::Aur(package) => &package.provides,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Content<'a> {
    Flathub {
        flathub: &'a Component,
        arch: Option<&'a Component>,
    },
    Arch(&'a Component),
    Written(&'a Component),
    AurOnly,
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct LinkedApp<'a> {
    pub(crate) id: String,
    pub(crate) content: Content<'a>,
    pub(crate) package: Package<'a>,
    pub(crate) link: Link,
    pub(crate) full_page: bool,
    pub(crate) variants: Vec<Package<'a>>,
    pub(crate) variant_fixes: Vec<VariantFix<'a>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum BrokenReason {
    PackageGone,
    AppGone,
    PackageLinkedTwice,
    PackageOutOfDate,
    AppNotLinked,
    SourceBroken,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct BrokenLine {
    pub(crate) table: CuratedTable,
    pub(crate) position: usize,
    pub(crate) reason: BrokenReason,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub(crate) struct Linked<'a> {
    pub(crate) apps: Vec<LinkedApp<'a>>,
    pub(crate) broken: Vec<BrokenLine>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum BuildKind {
    Plain,
    Prebuilt,
    Development,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct CuratedLine {
    table: CuratedTable,
    position: usize,
}

struct Claim<'a> {
    id: String,
    content: Content<'a>,
    package: Package<'a>,
    link: Link,
    curated_line: Option<CuratedLine>,
}

struct Index<'a> {
    by_name: HashMap<&'a str, Package<'a>>,
    by_homepage: HashMap<String, Vec<Package<'a>>>,
    by_stripped_name: HashMap<String, Vec<Package<'a>>>,
    arch_by_desktop_id: HashMap<String, Vec<&'a Component>>,
    arch_by_package: HashMap<&'a str, Vec<&'a Component>>,
}

impl<'a> Index<'a> {
    fn new(inputs: &'a Inputs) -> Index<'a> {
        let mut index = Index {
            by_name: HashMap::new(),
            by_homepage: HashMap::new(),
            by_stripped_name: HashMap::new(),
            arch_by_desktop_id: HashMap::new(),
            arch_by_package: HashMap::new(),
        };
        let repo = inputs.repo.iter().map(Package::Repo);
        let aur = inputs.aur.iter().map(Package::Aur);
        for package in repo.chain(aur) {
            if index.by_name.contains_key(package.name()) {
                continue;
            }
            index.by_name.insert(package.name(), package);
            let homepage = normalized_homepage(package.homepage());
            if !is_generic_homepage(&homepage) {
                index.by_homepage.entry(homepage).or_default().push(package);
            }
            let stripped = stripped_name(package.name());
            index
                .by_stripped_name
                .entry(stripped)
                .or_default()
                .push(package);
        }
        for component in &inputs.arch {
            for desktop_id in desktop_keys(component) {
                index
                    .arch_by_desktop_id
                    .entry(desktop_id)
                    .or_default()
                    .push(component);
            }
            for package in &component.packages {
                index
                    .arch_by_package
                    .entry(package.as_str())
                    .or_default()
                    .push(component);
            }
        }
        index
    }

    fn repo_package(&self, name: &str) -> Option<Package<'a>> {
        self.by_name
            .get(name)
            .copied()
            .filter(|package| package.source() == Source::Repo)
    }

    fn sole_arch_component(&self, package: &str) -> Option<&'a Component> {
        match self.arch_by_package.get(package).map(Vec::as_slice) {
            Some([component]) => Some(component),
            _ => None,
        }
    }
}

fn desktop_key(id: &str) -> String {
    id.strip_suffix(DESKTOP_FILE_SUFFIX)
        .unwrap_or(id)
        .to_lowercase()
}

fn desktop_keys(component: &Component) -> impl Iterator<Item = String> + '_ {
    let ids = iter::once(&component.id).chain(&component.desktop_ids);
    ids.map(String::as_str).map(desktop_key)
}

fn build_kind(package: &str) -> BuildKind {
    let suffix = BUILD_SUFFIXES.iter().find(|suffix| {
        package
            .strip_suffix(*suffix)
            .is_some_and(|head| head.ends_with(SUFFIX_MARKS))
    });
    match suffix {
        None => BuildKind::Plain,
        Some(suffix) if PREBUILT_SUFFIXES.contains(suffix) => BuildKind::Prebuilt,
        Some(_) => BuildKind::Development,
    }
}

fn winner_order(first: Package<'_>, second: Package<'_>, base: &str) -> Ordering {
    let rank = |package: Package<'_>| {
        (
            package.source() == Source::Aur,
            package.name().to_lowercase() != base,
            build_kind(package.name()),
            package.name().len(),
        )
    };
    rank(first)
        .cmp(&rank(second))
        .then_with(|| second.popularity().total_cmp(&first.popularity()))
        .then_with(|| first.name().cmp(second.name()))
}

fn winner<'a>(candidates: impl Iterator<Item = Package<'a>>, base: &str) -> Option<Package<'a>> {
    candidates.min_by(|first, second| winner_order(*first, *second, base))
}

fn id_claim<'a>(flathub: &'a Component, index: &Index<'a>) -> Option<Claim<'a>> {
    let components: Vec<&Component> = desktop_keys(flathub)
        .filter_map(|key| index.arch_by_desktop_id.get(&key))
        .flatten()
        .copied()
        .collect();
    let candidates = components
        .iter()
        .flat_map(|component| &component.packages)
        .filter_map(|package| index.repo_package(package));
    let package = winner(candidates, &name_key(&flathub.name))?;
    let arch = components
        .into_iter()
        .find(|component| component.packages.iter().any(|name| name == package.name()));
    Some(Claim {
        id: flathub.id.clone(),
        content: Content::Flathub { flathub, arch },
        package,
        link: Link::Id,
        curated_line: None,
    })
}

fn url_name_claim<'a>(flathub: &'a Component, index: &Index<'a>) -> Option<Claim<'a>> {
    let homepage = normalized_homepage(flathub.homepage.as_deref()?);
    if is_generic_homepage(&homepage) {
        return None;
    }
    let candidates = index
        .by_homepage
        .get(&homepage)?
        .iter()
        .copied()
        .filter(|package| package_matches_app(package.name(), &flathub.id, &flathub.name));
    let package = winner(candidates, &name_key(&flathub.name))?;
    Some(Claim {
        id: flathub.id.clone(),
        content: Content::Flathub {
            flathub,
            arch: index.sole_arch_component(package.name()),
        },
        package,
        link: Link::UrlName,
        curated_line: None,
    })
}

fn curated_claims<'a>(
    inputs: &'a Inputs,
    index: &Index<'a>,
    broken: &mut Vec<BrokenLine>,
) -> Vec<Claim<'a>> {
    let flathub_by_id: HashMap<&str, &Component> = inputs
        .flathub
        .iter()
        .map(|component| (component.id.as_str(), component))
        .collect();
    let mut claims = Vec::new();
    for (position, line) in inputs.curated.links.iter().enumerate() {
        let broken_as = |reason| BrokenLine {
            table: CuratedTable::Link,
            position,
            reason,
        };
        let Some(package) = index.by_name.get(line.package.as_str()).copied() else {
            broken.push(broken_as(BrokenReason::PackageGone));
            continue;
        };
        let arch = index.sole_arch_component(package.name());
        let arch_app = index
            .arch_by_desktop_id
            .get(&desktop_key(&line.app))
            .and_then(|components| components.first());
        let content = match (flathub_by_id.get(line.app.as_str()), arch_app) {
            (Some(&flathub), _) => Content::Flathub { flathub, arch },
            (None, Some(&component)) => Content::Arch(component),
            (None, None) => {
                broken.push(broken_as(BrokenReason::AppGone));
                continue;
            }
        };
        if let Package::Aur(aur) = package
            && aur.out_of_date
        {
            broken.push(broken_as(BrokenReason::PackageOutOfDate));
        }
        claims.push(Claim {
            id: line.app.clone(),
            content,
            package,
            link: Link::Curated,
            curated_line: Some(CuratedLine {
                table: CuratedTable::Link,
                position,
            }),
        });
    }
    claims
}

fn written_claims<'a>(
    inputs: &'a Inputs,
    index: &Index<'a>,
    broken: &mut Vec<BrokenLine>,
) -> Vec<Claim<'a>> {
    let mut claims = Vec::new();
    let lines = inputs.curated.apps.iter().zip(&inputs.written);
    for (position, (line, written)) in lines.enumerate() {
        let broken_as = |reason| BrokenLine {
            table: CuratedTable::App,
            position,
            reason,
        };
        let component = match written {
            Written::App(component) => component,
            Written::SourceBroken => {
                broken.push(broken_as(BrokenReason::SourceBroken));
                continue;
            }
            Written::Skipped => continue,
        };
        let Some(package) = index.by_name.get(line.package.as_str()).copied() else {
            broken.push(broken_as(BrokenReason::PackageGone));
            continue;
        };
        if let Package::Aur(aur) = package
            && aur.out_of_date
        {
            broken.push(broken_as(BrokenReason::PackageOutOfDate));
        }
        claims.push(Claim {
            id: line.app.clone(),
            content: Content::Written(component),
            package,
            link: Link::Curated,
            curated_line: Some(CuratedLine {
                table: CuratedTable::App,
                position,
            }),
        });
    }
    claims
}

fn rule_claims<'a>(inputs: &'a Inputs, index: &Index<'a>) -> Vec<Claim<'a>> {
    let curated_apps: HashSet<&str> = inputs
        .curated
        .links
        .iter()
        .map(|line| line.app.as_str())
        .chain(inputs.curated.apps.iter().map(|line| line.app.as_str()))
        .collect();
    inputs
        .flathub
        .iter()
        .filter(|flathub| !curated_apps.contains(flathub.id.as_str()))
        .filter_map(|flathub| id_claim(flathub, index).or_else(|| url_name_claim(flathub, index)))
        .collect()
}

fn one_app_per_package<'a>(claims: Vec<Claim<'a>>, broken: &mut Vec<BrokenLine>) -> Vec<Claim<'a>> {
    let mut by_package: BTreeMap<&str, Vec<Claim<'a>>> = BTreeMap::new();
    for claim in claims {
        by_package
            .entry(claim.package.name())
            .or_default()
            .push(claim);
    }
    let mut kept = Vec::new();
    for mut claims in by_package.into_values() {
        let curated: Vec<CuratedLine> = claims
            .iter()
            .filter_map(|claim| claim.curated_line)
            .collect();
        match curated.as_slice() {
            [] if claims.len() == 1 => kept.append(&mut claims),
            [] => {}
            [_] => kept.extend(
                claims
                    .into_iter()
                    .filter(|claim| claim.curated_line.is_some()),
            ),
            lines => broken.extend(lines.iter().map(|line| BrokenLine {
                table: line.table,
                position: line.position,
                reason: BrokenReason::PackageLinkedTwice,
            })),
        }
    }
    kept
}

fn arch_only_claims<'a>(
    inputs: &'a Inputs,
    index: &Index<'a>,
    kept: &[Claim<'a>],
) -> Vec<Claim<'a>> {
    let taken: HashSet<&str> = kept.iter().map(|claim| claim.package.name()).collect();
    let mut by_package: BTreeMap<&str, Vec<(&Component, Package<'a>)>> = BTreeMap::new();
    for component in &inputs.arch {
        let candidates = component
            .packages
            .iter()
            .filter_map(|package| index.repo_package(package));
        if let Some(package) = winner(candidates, &name_key(&component.name))
            && !taken.contains(package.name())
        {
            by_package
                .entry(package.name())
                .or_default()
                .push((component, package));
        }
    }
    by_package
        .into_values()
        .filter_map(|components| match components.as_slice() {
            [(component, package)] => Some(Claim {
                id: arch_app_id(component),
                content: Content::Arch(component),
                package: *package,
                link: Link::Id,
                curated_line: None,
            }),
            _ => None,
        })
        .collect()
}

fn arch_app_id(component: &Component) -> String {
    let id = &component.id;
    id.strip_suffix(DESKTOP_FILE_SUFFIX)
        .unwrap_or(id)
        .to_owned()
}

fn is_library(package: &AurPackage) -> bool {
    let name = package.name.as_str();
    LIBRARY_PREFIXES
        .iter()
        .any(|prefix| name.starts_with(prefix))
        || LIBRARY_SUFFIXES.iter().any(|suffix| name.ends_with(suffix))
        || package
            .provides
            .iter()
            .any(|entry| package_name_of(entry).ends_with(SHARED_OBJECT_SUFFIX))
}

fn earns_full_page(package: &AurPackage, now: SystemTime) -> bool {
    let fresh = now
        .duration_since(package.last_modified)
        .ok()
        .is_none_or(|age| age <= FULL_PAGE_FRESHNESS);
    package.votes >= FULL_PAGE_VOTES
        && fresh
        && !package.out_of_date
        && !package.name.ends_with(GIT_SUFFIX)
        && !is_library(package)
}

fn aur_only_claims<'a>(
    inputs: &'a Inputs,
    index: &Index<'a>,
    kept: &[Claim<'a>],
    now: SystemTime,
) -> Vec<Claim<'a>> {
    let mut taken: HashSet<String> = kept
        .iter()
        .map(|claim| stripped_name(claim.package.name()))
        .collect();
    taken.extend(kept.iter().map(|claim| claim.id.to_lowercase()));
    let mut by_key: BTreeMap<String, Vec<Package<'a>>> = BTreeMap::new();
    for package in &inputs.aur {
        let shadowed = index.repo_package(&package.name).is_some();
        let key = stripped_name(&package.name);
        if !shadowed && earns_full_page(package, now) && !taken.contains(&key) {
            by_key.entry(key).or_default().push(Package::Aur(package));
        }
    }
    by_key
        .into_iter()
        .filter_map(|(key, packages)| {
            let package = winner(packages.into_iter(), &key)?;
            Some(Claim {
                id: key,
                content: Content::AurOnly,
                package,
                link: Link::Id,
                curated_line: None,
            })
        })
        .collect()
}

fn display_name(content: Content<'_>) -> Option<&str> {
    match content {
        Content::Flathub { flathub, .. } => Some(flathub.name.as_str()),
        Content::Arch(component) | Content::Written(component) => Some(component.name.as_str()),
        Content::AurOnly => None,
    }
}

fn same_app(base: &Claim<'_>, versioned: &Claim<'_>, version: &str) -> bool {
    let (Some(base_name), Some(versioned_name)) =
        (display_name(base.content), display_name(versioned.content))
    else {
        return false;
    };
    let base_id = base.id.to_lowercase();
    let versioned_id = versioned.id.to_lowercase();
    name_key(base_name) == name_key(versioned_name)
        || version_suffix(&versioned_id, &base_id) == Some(version)
}

fn unversioned_claim<'kept, 'a>(
    claim: &Claim<'a>,
    by_package: &HashMap<&str, &'kept Claim<'a>>,
) -> Option<&'kept Claim<'a>> {
    let name = claim.package.name();
    (1..name.len())
        .filter_map(|end| name.get(..end))
        .filter_map(|base| by_package.get(base).copied())
        .find(|base| {
            version_suffix(name, base.package.name())
                .is_some_and(|version| same_app(base, claim, version))
        })
}

fn folded_versions<'a>(
    kept: &[Claim<'a>],
    alone: &HashSet<&str>,
) -> HashMap<String, Vec<Package<'a>>> {
    let by_package: HashMap<&str, &Claim<'a>> = kept
        .iter()
        .map(|claim| (claim.package.name(), claim))
        .collect();
    let mut folded: HashMap<String, Vec<Package<'a>>> = HashMap::new();
    for claim in kept {
        if alone.contains(claim.package.name()) {
            continue;
        }
        let Some(base) = unversioned_claim(claim, &by_package) else {
            continue;
        };
        folded
            .entry(base.id.clone())
            .or_default()
            .push(claim.package);
    }
    folded
}

fn variant_fix(line: &CuratedVariant) -> VariantFix<'_> {
    match line.place {
        VariantPlace::Joins(_) => VariantFix::Joins(&line.package),
        VariantPlace::Alone => VariantFix::Alone(&line.package),
    }
}

struct Grouping<'a, 'set> {
    index: &'set Index<'a>,
    winners: &'set HashSet<&'a str>,
    alone: &'set HashSet<&'a str>,
    folded: &'set HashMap<String, Vec<Package<'a>>>,
    curated: &'a [CuratedVariant],
}

impl<'a> Grouping<'a, '_> {
    fn folded_into(&self, app_id: &str) -> impl Iterator<Item = Package<'a>> {
        self.folded.get(app_id).into_iter().flatten().copied()
    }

    fn variants(&self, app_id: &str, winner: Package<'a>) -> Vec<Package<'a>> {
        let key = stripped_name(winner.name());
        let by_rule = self
            .index
            .by_stripped_name
            .get(&key)
            .into_iter()
            .flatten()
            .copied()
            .filter(|package| is_variant(package.name(), package.provided(), &key))
            .filter(|package| !self.alone.contains(package.name()));
        let joined = self
            .curated
            .iter()
            .filter(|line| matches!(&line.place, VariantPlace::Joins(app) if app == app_id))
            .filter_map(|line| self.index.by_name.get(line.package.as_str()).copied());
        let mut variants: Vec<Package<'a>> = by_rule
            .chain(joined)
            .chain(self.folded_into(app_id))
            .filter(|package| !self.winners.contains(package.name()))
            .collect();
        variants.sort_by_key(|package| package.name());
        variants.dedup_by_key(|package| package.name());
        variants
    }

    fn fixes(&self, app_id: &str, winner: Package<'_>) -> Vec<VariantFix<'a>> {
        let key = stripped_name(winner.name());
        let curated = self
            .curated
            .iter()
            .filter(|line| match &line.place {
                VariantPlace::Joins(app) => app == app_id,
                VariantPlace::Alone => stripped_name(&line.package) == key,
            })
            .map(variant_fix);
        let folded = self
            .folded_into(app_id)
            .map(|package| VariantFix::Joins(package.name()));
        curated.chain(folded).collect()
    }
}

fn broken_variant_lines(
    inputs: &Inputs,
    index: &Index<'_>,
    apps: &[LinkedApp<'_>],
) -> Vec<BrokenLine> {
    let app_ids: HashSet<&str> = apps.iter().map(|app| app.id.as_str()).collect();
    let reason = |line: &CuratedVariant| {
        if !index.by_name.contains_key(line.package.as_str()) {
            return Some(BrokenReason::PackageGone);
        }
        match &line.place {
            VariantPlace::Joins(app) if !app_ids.contains(app.as_str()) => {
                Some(BrokenReason::AppNotLinked)
            }
            _ => None,
        }
    };
    inputs
        .curated
        .variants
        .iter()
        .enumerate()
        .filter_map(|(position, line)| {
            Some(BrokenLine {
                table: CuratedTable::Variant,
                position,
                reason: reason(line)?,
            })
        })
        .collect()
}

#[must_use]
pub(crate) fn linked_apps(inputs: &Inputs, now: SystemTime) -> Linked<'_> {
    let index = Index::new(inputs);
    let mut broken = Vec::new();
    let mut claims = curated_claims(inputs, &index, &mut broken);
    claims.extend(written_claims(inputs, &index, &mut broken));
    claims.extend(rule_claims(inputs, &index));
    let mut kept = one_app_per_package(claims, &mut broken);
    kept.extend(arch_only_claims(inputs, &index, &kept));
    kept.extend(aur_only_claims(inputs, &index, &kept, now));
    let alone: HashSet<&str> = inputs
        .curated
        .variants
        .iter()
        .filter(|line| line.place == VariantPlace::Alone)
        .map(|line| line.package.as_str())
        .collect();
    let folded = folded_versions(&kept, &alone);
    let folded_packages: HashSet<&str> = folded
        .values()
        .flatten()
        .map(|package| package.name())
        .collect();
    kept.retain(|claim| !folded_packages.contains(claim.package.name()));
    let winners: HashSet<&str> = kept.iter().map(|claim| claim.package.name()).collect();
    let grouping = Grouping {
        index: &index,
        winners: &winners,
        alone: &alone,
        folded: &folded,
        curated: &inputs.curated.variants,
    };
    let mut apps: Vec<LinkedApp<'_>> = kept
        .into_iter()
        .map(|claim| LinkedApp {
            full_page: match claim.package {
                Package::Repo(_) => true,
                Package::Aur(aur) => claim.link == Link::Curated || earns_full_page(aur, now),
            },
            variants: grouping.variants(&claim.id, claim.package),
            variant_fixes: grouping.fixes(&claim.id, claim.package),
            id: claim.id,
            content: claim.content,
            package: claim.package,
            link: claim.link,
        })
        .collect();
    apps.sort_by(|first, second| first.id.cmp(&second.id));
    apps.dedup_by(|later, earlier| later.id == earlier.id);
    broken.extend(broken_variant_lines(inputs, &index, &apps));
    Linked { apps, broken }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curated::Curated;
    use crate::curated::CuratedApp;
    use crate::curated::CuratedLink;
    use crate::curated::OwnText;

    const DAY: Duration = Duration::from_hours(24);

    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + 20_000 * DAY
    }

    fn flathub(id: &str, name: &str, homepage: &str) -> Component {
        Component {
            id: id.to_owned(),
            name: name.to_owned(),
            homepage: Some(homepage.to_owned()),
            desktop_ids: vec![format!("{id}.desktop")],
            ..Component::default()
        }
    }

    fn arch(id: &str, name: &str, package: &str) -> Component {
        Component {
            id: id.to_owned(),
            name: name.to_owned(),
            desktop_ids: vec![id.to_owned()],
            packages: vec![package.to_owned()],
            ..Component::default()
        }
    }

    fn repo(name: &str, url: &str) -> RepoPackage {
        RepoPackage {
            name: name.to_owned(),
            version: "1.0-1".to_owned(),
            description: String::new(),
            url: url.to_owned(),
            provides: Vec::new(),
            built: now(),
        }
    }

    fn aur(name: &str, url: &str, provides: &[&str]) -> AurPackage {
        AurPackage {
            name: name.to_owned(),
            base: name.to_owned(),
            version: "1.0-1".to_owned(),
            description: String::new(),
            url: url.to_owned(),
            votes: 10,
            popularity: 1.0,
            out_of_date: false,
            last_modified: now() - DAY,
            provides: provides.iter().map(|&name| name.to_owned()).collect(),
        }
    }

    fn inputs() -> Inputs {
        Inputs {
            flathub: Vec::new(),
            arch: Vec::new(),
            repo: Vec::new(),
            aur: Vec::new(),
            curated: Curated::default(),
            written: Vec::new(),
        }
    }

    fn written_entry(app: &str, package: &str) -> CuratedApp {
        CuratedApp {
            app: app.to_owned(),
            package: package.to_owned(),
            from: None,
            own: OwnText::default(),
        }
    }

    fn app<'a>(linked: &'a Linked<'_>, id: &str) -> &'a LinkedApp<'a> {
        linked.apps.iter().find(|app| app.id == id).unwrap()
    }

    fn package_of(inputs: &Inputs, id: &str) -> Option<String> {
        let linked = linked_apps(inputs, now());
        let app = linked.apps.iter().find(|app| app.id == id)?;
        Some(app.package.name().to_owned())
    }

    fn names(packages: &[Package<'_>]) -> Vec<String> {
        packages
            .iter()
            .map(|package| package.name().to_owned())
            .collect()
    }

    #[test]
    fn flathub_id_equal_to_an_arch_catalog_id_links_its_package() {
        let mut inputs = inputs();
        inputs
            .flathub
            .push(flathub("org.gimp.GIMP", "GIMP", "https://www.gimp.org/"));
        inputs.arch.push(arch("org.gimp.GIMP", "GIMP", "gimp"));
        inputs.repo.push(repo("gimp", "https://example.org/other"));
        let linked = linked_apps(&inputs, now());
        let gimp = app(&linked, "org.gimp.GIMP");
        assert_eq!(gimp.link, Link::Id);
        assert_eq!(gimp.package.name(), "gimp");
        assert!(matches!(
            gimp.content,
            Content::Flathub { arch: Some(_), .. }
        ));
        assert_eq!(linked.apps.len(), 1);
    }

    #[test]
    fn flathub_desktop_id_equal_to_an_arch_desktop_id_links_its_package() {
        let mut inputs = inputs();
        let mut foot = flathub(
            "page.codeberg.dnkl.foot",
            "Foot",
            "https://codeberg.org/dnkl",
        );
        foot.desktop_ids = vec!["foot.desktop".to_owned()];
        inputs.flathub.push(foot);
        inputs.arch.push(arch("foot.desktop", "Foot", "foot"));
        inputs.repo.push(repo("foot", ""));
        assert_eq!(
            package_of(&inputs, "page.codeberg.dnkl.foot").as_deref(),
            Some("foot")
        );
    }

    #[test]
    fn equal_homepage_and_matching_name_links_an_aur_package() {
        let mut inputs = inputs();
        inputs.flathub.push(flathub(
            "org.localsend.localsend_app",
            "LocalSend",
            "https://localsend.org/",
        ));
        inputs
            .aur
            .push(aur("localsend-bin", "http://www.localsend.org", &[]));
        let linked = linked_apps(&inputs, now());
        let localsend = app(&linked, "org.localsend.localsend_app");
        assert_eq!(localsend.link, Link::UrlName);
        assert_eq!(localsend.package.name(), "localsend-bin");
    }

    #[test]
    fn equal_homepage_alone_links_nothing() {
        let mut inputs = inputs();
        inputs.flathub.push(flathub(
            "org.example.Viewer",
            "Viewer",
            "https://example.org",
        ));
        inputs
            .aur
            .push(aur("example-tools", "https://example.org/", &[]));
        assert_eq!(package_of(&inputs, "org.example.Viewer"), None);
    }

    #[test]
    fn a_forge_owner_page_is_too_generic_to_link() {
        let mut inputs = inputs();
        inputs.flathub.push(flathub(
            "org.kde.Viewer",
            "Viewer",
            "https://invent.kde.org/kde",
        ));
        inputs
            .aur
            .push(aur("viewer", "https://invent.kde.org/kde", &[]));
        assert_eq!(package_of(&inputs, "org.kde.Viewer"), None);
    }

    #[test]
    fn the_winner_is_repo_then_base_name_then_bin_then_git() {
        let mut inputs = inputs();
        inputs
            .flathub
            .push(flathub("org.example.Foo", "Foo", "https://foo.org"));
        inputs.aur.push(aur("foo-git", "https://foo.org", &[]));
        assert_eq!(
            package_of(&inputs, "org.example.Foo").as_deref(),
            Some("foo-git")
        );
        inputs.aur.push(aur("foo-bin", "https://foo.org", &[]));
        assert_eq!(
            package_of(&inputs, "org.example.Foo").as_deref(),
            Some("foo-bin")
        );
        inputs.aur.push(aur("foo", "https://foo.org", &[]));
        assert_eq!(
            package_of(&inputs, "org.example.Foo").as_deref(),
            Some("foo")
        );
        inputs.repo.push(repo("foo-beta", "https://foo.org"));
        assert_eq!(
            package_of(&inputs, "org.example.Foo").as_deref(),
            Some("foo-beta")
        );
    }

    #[test]
    fn among_equal_builds_the_shorter_then_more_popular_name_wins() {
        let mut inputs = inputs();
        inputs
            .flathub
            .push(flathub("org.example.Foo", "Foo", "https://foo.org"));
        inputs.aur.push(aur("foo-electron", "https://foo.org", &[]));
        inputs.aur.push(aur("foo-wayland", "https://foo.org", &[]));
        assert_eq!(
            package_of(&inputs, "org.example.Foo").as_deref(),
            Some("foo-wayland")
        );
        let mut popular = aur("foo-flatpak", "https://foo.org", &[]);
        popular.popularity = 5.0;
        inputs.aur.push(popular);
        assert_eq!(
            package_of(&inputs, "org.example.Foo").as_deref(),
            Some("foo-flatpak")
        );
    }

    #[test]
    fn two_apps_wanting_one_package_both_go() {
        let mut inputs = inputs();
        inputs
            .flathub
            .push(flathub("org.kde.kate", "Kate", "https://kate-editor.org"));
        inputs.flathub.push(flathub(
            "org.kde.kwrite",
            "KWrite",
            "https://kate-editor.org",
        ));
        inputs.arch.push(arch("org.kde.kate", "Kate", "kate"));
        inputs.arch.push(arch("org.kde.kwrite", "KWrite", "kate"));
        inputs.repo.push(repo("kate", "https://kate-editor.org"));
        assert!(linked_apps(&inputs, now()).apps.is_empty());
    }

    #[test]
    fn a_curated_link_settles_a_package_two_apps_want() {
        let mut inputs = inputs();
        inputs
            .flathub
            .push(flathub("org.kde.kate", "Kate", "https://kate-editor.org"));
        inputs.flathub.push(flathub(
            "org.kde.kwrite",
            "KWrite",
            "https://kate-editor.org",
        ));
        inputs.arch.push(arch("org.kde.kate", "Kate", "kate"));
        inputs.arch.push(arch("org.kde.kwrite", "KWrite", "kate"));
        inputs.repo.push(repo("kate", "https://kate-editor.org"));
        inputs.curated.links.push(CuratedLink {
            app: "org.kde.kate".to_owned(),
            package: "kate".to_owned(),
        });
        let linked = linked_apps(&inputs, now());
        assert_eq!(linked.apps.len(), 1);
        assert_eq!(app(&linked, "org.kde.kate").link, Link::Curated);
    }

    #[test]
    fn curated_lines_naming_gone_apps_or_packages_are_broken() {
        let mut inputs = inputs();
        inputs.repo.push(repo("kate", ""));
        for (app, package) in [("org.gone.App", "kate"), ("org.kde.kate", "gone")] {
            inputs.curated.links.push(CuratedLink {
                app: app.to_owned(),
                package: package.to_owned(),
            });
        }
        let reasons: Vec<BrokenReason> = linked_apps(&inputs, now())
            .broken
            .iter()
            .map(|line| line.reason)
            .collect();
        assert_eq!(reasons, [BrokenReason::AppGone, BrokenReason::PackageGone]);
    }

    #[test]
    fn an_arch_catalog_app_without_flathub_content_still_links() {
        let mut inputs = inputs();
        inputs.arch.push(arch("acme.desktop", "Acme", "plan9port"));
        inputs.repo.push(repo("plan9port", ""));
        let linked = linked_apps(&inputs, now());
        let acme = app(&linked, "acme");
        assert!(matches!(acme.content, Content::Arch(_)));
        assert!(acme.full_page);
    }

    #[test]
    fn variants_share_the_stripped_name_and_provide_it() {
        let mut inputs = inputs();
        inputs.flathub.push(flathub(
            "org.localsend.localsend_app",
            "LocalSend",
            "https://localsend.org",
        ));
        inputs.arch.push(arch(
            "org.localsend.localsend_app",
            "LocalSend",
            "localsend",
        ));
        inputs.repo.push(repo("localsend", ""));
        inputs
            .aur
            .push(aur("localsend-bin", "", &["localsend=1.19.0"]));
        inputs.aur.push(aur("localsend-git", "", &[]));
        inputs.aur.push(aur("localsend-cli", "", &["localsend"]));
        let linked = linked_apps(&inputs, now());
        let localsend = app(&linked, "org.localsend.localsend_app");
        assert_eq!(names(&localsend.variants), ["localsend-bin"]);
    }

    #[test]
    fn curated_variant_lines_move_packages_in_and_out_of_a_group() {
        let mut inputs = inputs();
        inputs
            .arch
            .push(arch("localsend.desktop", "LocalSend", "localsend"));
        inputs.repo.push(repo("localsend", ""));
        inputs.aur.push(aur("localsend-bin", "", &["localsend"]));
        inputs.aur.push(aur("localsend-git", "", &[]));
        inputs.curated = "[[variant]]\npackage = \"localsend-bin\"\nalone = true\n\n\
             [[variant]]\npackage = \"localsend-git\"\napp = \"localsend\"\n"
            .parse()
            .unwrap();
        let linked = linked_apps(&inputs, now());
        let localsend = app(&linked, "localsend");
        assert_eq!(names(&localsend.variants), ["localsend-git"]);
        assert_eq!(localsend.variant_fixes.len(), 2);
        assert!(linked.broken.is_empty());
    }

    #[test]
    fn a_versioned_package_of_the_same_app_becomes_a_variant() {
        let mut inputs = inputs();
        inputs.arch.push(arch("fluid.desktop", "FLUID", "fltk"));
        inputs
            .arch
            .push(arch("fluid1.3.desktop", "FLUID", "fltk1.3"));
        inputs.repo.push(repo("fltk", ""));
        inputs.repo.push(repo("fltk1.3", ""));
        let linked = linked_apps(&inputs, now());
        let ids: Vec<&str> = linked.apps.iter().map(|app| app.id.as_str()).collect();
        assert_eq!(ids, ["fluid"]);
        let fluid = app(&linked, "fluid");
        assert_eq!(fluid.package.name(), "fltk");
        assert_eq!(names(&fluid.variants), ["fltk1.3"]);
        assert_eq!(fluid.variant_fixes, [VariantFix::Joins("fltk1.3")]);
    }

    #[test]
    fn a_shared_name_prefix_or_another_app_never_folds() {
        let mut inputs = inputs();
        inputs.arch.push(arch("vim.desktop", "Vim", "vim"));
        inputs.arch.push(arch("vimb.desktop", "Vimb", "vimb"));
        inputs.arch.push(arch("foo.desktop", "Foo", "foo"));
        inputs
            .arch
            .push(arch("barview.desktop", "Bar Viewer", "foo2"));
        for name in ["vim", "vimb", "foo", "foo2"] {
            inputs.repo.push(repo(name, ""));
        }
        let linked = linked_apps(&inputs, now());
        let ids: Vec<&str> = linked.apps.iter().map(|app| app.id.as_str()).collect();
        assert_eq!(ids, ["barview", "foo", "vim", "vimb"]);
        assert!(linked.apps.iter().all(|app| app.variants.is_empty()));
    }

    #[test]
    fn a_curated_alone_line_keeps_a_versioned_package_its_own_app() {
        let mut inputs = inputs();
        inputs.arch.push(arch("fluid.desktop", "FLUID", "fltk"));
        inputs
            .arch
            .push(arch("fluid1.3.desktop", "FLUID", "fltk1.3"));
        inputs.repo.push(repo("fltk", ""));
        inputs.repo.push(repo("fltk1.3", ""));
        inputs.curated = "[[variant]]\npackage = \"fltk1.3\"\nalone = true\n"
            .parse()
            .unwrap();
        let linked = linked_apps(&inputs, now());
        let ids: Vec<&str> = linked.apps.iter().map(|app| app.id.as_str()).collect();
        assert_eq!(ids, ["fluid", "fluid1.3"]);
    }

    #[test]
    fn popular_fresh_aur_apps_get_a_page_of_their_own() {
        let mut inputs = inputs();
        let mut brave = aur("brave-bin", "https://brave.com", &["brave"]);
        brave.votes = 300;
        let mut brave_git = aur("brave-git", "https://brave.com", &["brave"]);
        brave_git.votes = 250;
        let mut stale = aur("oldapp", "", &[]);
        stale.votes = 900;
        stale.last_modified = now() - 400 * DAY;
        let mut flagged = aur("flagged", "", &[]);
        flagged.votes = 900;
        flagged.out_of_date = true;
        let mut binding = aur("python-popular", "", &[]);
        binding.votes = 900;
        inputs
            .aur
            .extend([brave, brave_git, stale, flagged, binding]);
        let linked = linked_apps(&inputs, now());
        let ids: Vec<&str> = linked.apps.iter().map(|app| app.id.as_str()).collect();
        assert_eq!(ids, ["brave"]);
        let brave = app(&linked, "brave");
        assert_eq!(brave.package.name(), "brave-bin");
        assert!(brave.full_page);
        assert_eq!(names(&brave.variants), ["brave-git"]);
    }

    #[test]
    fn a_linked_aur_app_below_the_vote_line_has_no_full_page() {
        let mut inputs = inputs();
        inputs
            .flathub
            .push(flathub("org.example.Foo", "Foo", "https://foo.org"));
        inputs.aur.push(aur("foo", "https://foo.org", &[]));
        let linked = linked_apps(&inputs, now());
        assert!(!app(&linked, "org.example.Foo").full_page);
    }

    #[test]
    fn a_written_app_gets_a_full_page_for_its_package_below_the_vote_line() {
        let mut inputs = inputs();
        inputs
            .aur
            .push(aur("viewer-bin", "https://example.net", &[]));
        inputs
            .curated
            .apps
            .push(written_entry("net.example.Viewer", "viewer-bin"));
        inputs.written.push(Written::App(Box::new(Component {
            id: "net.example.Viewer".to_owned(),
            name: "Viewer".to_owned(),
            ..Component::default()
        })));
        let linked = linked_apps(&inputs, now());
        let viewer = app(&linked, "net.example.Viewer");
        assert_eq!(viewer.link, Link::Curated);
        assert!(viewer.full_page);
        assert!(
            matches!(viewer.content, Content::Written(component) if component.name == "Viewer")
        );
        assert!(linked.broken.is_empty());
    }

    #[test]
    fn a_written_app_that_joined_flathub_keeps_its_written_page_and_package() {
        let mut inputs = inputs();
        inputs.flathub.push(flathub(
            "net.example.Viewer",
            "Viewer",
            "https://example.net/viewer",
        ));
        inputs.aur = vec![
            aur("viewer", "https://example.net/viewer", &[]),
            aur("viewer-bin", "https://example.net/viewer", &[]),
        ];
        inputs
            .curated
            .apps
            .push(written_entry("net.example.Viewer", "viewer-bin"));
        inputs.written.push(Written::App(Box::new(Component {
            id: "net.example.Viewer".to_owned(),
            name: "Viewer".to_owned(),
            ..Component::default()
        })));
        let linked = linked_apps(&inputs, now());
        let viewer = app(&linked, "net.example.Viewer");
        assert_eq!(viewer.package.name(), "viewer-bin");
        assert!(matches!(viewer.content, Content::Written(_)));
        assert!(linked.broken.is_empty());
    }

    #[test]
    fn a_written_app_whose_package_only_mars_ships_links_it_as_a_repo_package() {
        let mut inputs = inputs();
        inputs
            .repo
            .push(repo("mars-ext-claude", "https://getmars.dev"));
        inputs
            .curated
            .apps
            .push(written_entry("mars-ext-claude", "mars-ext-claude"));
        inputs.written.push(Written::App(Box::new(Component {
            id: "mars-ext-claude".to_owned(),
            name: "Claude".to_owned(),
            ..Component::default()
        })));
        let linked = linked_apps(&inputs, now());
        let claude = app(&linked, "mars-ext-claude");
        assert_eq!(claude.package.name(), "mars-ext-claude");
        assert_eq!(claude.package.source(), Source::Repo);
        assert!(claude.full_page);
        assert!(linked.broken.is_empty());
    }

    #[test]
    fn a_written_app_whose_file_or_package_is_gone_is_broken() {
        let mut inputs = inputs();
        inputs.curated.apps.extend([
            written_entry("net.example.Gone", "viewer-bin"),
            written_entry("net.example.Missing", "missing-bin"),
            written_entry("net.example.Later", "viewer-bin"),
        ]);
        inputs.written.extend([
            Written::SourceBroken,
            Written::App(Box::default()),
            Written::Skipped,
        ]);
        let linked = linked_apps(&inputs, now());
        assert!(linked.apps.is_empty());
        let reasons: Vec<(usize, BrokenReason)> = linked
            .broken
            .iter()
            .map(|line| (line.position, line.reason))
            .collect();
        assert_eq!(
            reasons,
            [
                (0, BrokenReason::SourceBroken),
                (1, BrokenReason::PackageGone)
            ]
        );
    }
}
