use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::HashMap;
use std::collections::HashSet;
use std::time::SystemTime;

use mars_store_catalog::Brand;
use mars_store_catalog::Categories;
use mars_store_catalog::Category;
use mars_store_catalog::IconHash;
use mars_store_catalog::Link;
use mars_store_catalog::Popularity;
use mars_store_catalog::Source;
use mars_store_catalog::VariantFix;
use mars_store_catalog::is_subcategory;
use mars_store_catalog::normalized_homepage;
use mars_store_catalog::plain_licence;
use mars_store_catalog::sentence_case;

use crate::appstream::Component;
use crate::appstream::Icon;
use crate::appstream::IconKind;
use crate::appstream::Image;
use crate::appstream::ImageKind;
use crate::appstream::Scheme;
use crate::appstream::Shot;
use crate::aur_clone::DesktopEntry;
use crate::aur_clone::Snapshot;
use crate::linking::Content;
use crate::linking::LinkedApp;
use crate::linking::Package;

const FLATPAK_WORDS: [&str; 2] = ["flatpak", "flathub"];
const PACKAGING_MARKS: [&str; 15] = [
    "unofficial",
    "not supported",
    "not affiliated",
    "not officially",
    "not verified",
    "sandbox",
    "flatpak run",
    "this flatpak",
    "wrapper",
    "repackag",
    "packaged",
    "permission",
    "--filesystem",
    "flatpak override",
    "flatseal",
];
const LEAD_IN_END: char = ':';
pub(crate) const SHOWN_WIDTH: u32 = 1248;
const ICON_WIDTH: u32 = 128;
const MOST_SCREENSHOTS: usize = 10;
const MOST_RELEASES: usize = 10;
const HTTPS: &str = "https://";
const WEB_SCHEMES: [&str; 2] = ["http", "https"];
const WORD_MARKS: [char; 3] = ['-', '_', '.'];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum IconSource<'a> {
    Url(&'a str),
    Arch(&'a str),
    Png(&'a [u8]),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ShotHost {
    Upstream,
    Ours,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct ShotContent<'a> {
    pub(crate) url: Cow<'a, str>,
    pub(crate) host: ShotHost,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) hash_from: &'a str,
    pub(crate) blurhash: String,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct ReleaseContent<'a> {
    pub(crate) version: &'a str,
    pub(crate) date: SystemTime,
    pub(crate) text: String,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct AppContent<'a> {
    pub(crate) id: String,
    pub(crate) name: &'a str,
    pub(crate) summary: &'a str,
    pub(crate) package: &'a str,
    pub(crate) version: &'a str,
    pub(crate) changed: SystemTime,
    pub(crate) popularity: Popularity,
    pub(crate) source: Source,
    pub(crate) link: Link,
    pub(crate) full_page: bool,
    pub(crate) brand: Option<Brand>,
    pub(crate) icon_source: Option<IconSource<'a>>,
    pub(crate) icon: Option<IconHash>,
    pub(crate) search: String,
    pub(crate) description: Vec<&'a str>,
    pub(crate) developer: Option<&'a str>,
    pub(crate) licence: Option<String>,
    pub(crate) homepage: Option<String>,
    pub(crate) desktop_id: Option<&'a str>,
    pub(crate) flathub_id: Option<&'a str>,
    pub(crate) categories: Vec<&'a str>,
    pub(crate) screenshots: Vec<ShotContent<'a>>,
    pub(crate) releases: Vec<ReleaseContent<'a>>,
    pub(crate) variant_fixes: Vec<VariantFix<'a>>,
}

pub(crate) struct Sources<'a> {
    pub(crate) snapshots: &'a HashMap<String, Snapshot>,
    pub(crate) popularity: &'a HashMap<String, Popularity>,
}

struct PackageFacts<'a> {
    name: &'a str,
    version: &'a str,
    changed: SystemTime,
    summary: &'a str,
    homepage: &'a str,
}

fn facts(package: Package<'_>) -> PackageFacts<'_> {
    match package {
        Package::Repo(repo) => PackageFacts {
            name: &repo.name,
            version: &repo.version,
            changed: repo.built,
            summary: &repo.description,
            homepage: &repo.url,
        },
        Package::Aur(aur) => PackageFacts {
            name: &aur.name,
            version: &aur.version,
            changed: aur.last_modified,
            summary: &aur.description,
            homepage: &aur.url,
        },
    }
}

struct Texts<'a> {
    flathub: Option<&'a Component>,
    arch: Option<&'a Component>,
    written: Option<&'a Component>,
    preferred: Vec<&'a Component>,
    snapshot: Option<&'a Snapshot>,
    desktop: Option<&'a DesktopEntry>,
}

impl<'a> Texts<'a> {
    fn of(content: Content<'a>, package: Package<'a>, sources: &Sources<'a>) -> Option<Texts<'a>> {
        let (flathub, arch, written) = match content {
            Content::Flathub { flathub, arch } => (Some(flathub), arch, None),
            Content::Arch(arch) => (None, Some(arch), None),
            Content::Written(written) => (None, None, Some(written)),
            Content::AurOnly => (None, None, None),
        };
        let (snapshot, desktop) = match (content, package) {
            (Content::AurOnly, Package::Aur(aur)) => {
                let snapshot = sources.snapshots.get(&aur.base)?;
                (Some(snapshot), Some(snapshot.desktop.as_ref()?))
            }
            _ => (None, None),
        };
        Some(Texts {
            flathub,
            arch,
            written,
            preferred: flathub.into_iter().chain(arch).chain(written).collect(),
            snapshot,
            desktop,
        })
    }

    fn name(&self, package: &'a str) -> &'a str {
        first_text(&self.preferred, |component| &component.name)
            .or(self.desktop.map(|entry| entry.name.as_str()))
            .unwrap_or(package)
    }

    fn summary(&self, package: &'a str) -> &'a str {
        first_text(&self.preferred, |component| &component.summary)
            .or(self
                .desktop
                .map(|entry| entry.comment.as_str())
                .filter(|comment| !comment.is_empty()))
            .unwrap_or(package)
    }

    fn listed(
        &self,
        pick: impl Fn(&'a Component) -> &'a Vec<String>,
        from_desktop: impl Fn(&'a DesktopEntry) -> &'a Vec<String>,
    ) -> Vec<&'a str> {
        first_list(&self.preferred, pick)
            .or(self
                .desktop
                .map(|entry| from_desktop(entry).iter().map(String::as_str).collect()))
            .unwrap_or_default()
    }

    fn homepage(&self, package: &str) -> Option<String> {
        self.preferred
            .iter()
            .filter_map(|component| component.homepage.as_deref())
            .chain([package])
            .find(|url| is_web_address(url))
            .map(|url| url.trim().to_owned())
    }

    fn desktop_id(&self) -> Option<&'a str> {
        self.arch
            .into_iter()
            .chain(self.flathub)
            .chain(self.written)
            .find_map(|component| component.desktop_ids.first())
            .map(String::as_str)
            .or(self.desktop.map(|entry| entry.file.as_str()))
    }

    fn description(&self, about_flatpak: bool) -> Vec<&'a str> {
        self.preferred
            .iter()
            .find(|component| !component.description.is_empty())
            .map(|component| kept_paragraphs(&component.description, about_flatpak))
            .unwrap_or_default()
    }

    fn developer(&self) -> Option<&'a str> {
        self.preferred
            .iter()
            .find_map(|component| component.developer.as_deref())
    }

    fn shot_host(&self) -> ShotHost {
        match self.written {
            Some(_) => ShotHost::Ours,
            None => ShotHost::Upstream,
        }
    }

    fn licence(&self) -> Option<String> {
        self.preferred
            .iter()
            .find_map(|component| component.licence.as_deref())
            .map(plain_licence)
    }
}

pub(crate) fn drafted<'a>(app: LinkedApp<'a>, sources: &Sources<'a>) -> Option<AppContent<'a>> {
    let LinkedApp {
        id,
        content,
        package,
        link,
        full_page,
        variant_fixes,
        ..
    } = app;
    let facts = facts(package);
    let texts = Texts::of(content, package, sources)?;
    let name = texts.name(facts.name);
    let summary = texts.summary(facts.summary);
    let about_flatpak = mentions_flatpak(name) || mentions_flatpak(summary);
    let categories = texts.listed(|component| &component.categories, |entry| &entry.categories);
    let keywords = texts.listed(|component| &component.keywords, |entry| &entry.keywords);
    Some(AppContent {
        id,
        name,
        summary,
        package: facts.name,
        version: facts.version,
        changed: facts.changed,
        popularity: sources
            .popularity
            .get(facts.name)
            .copied()
            .unwrap_or_default(),
        source: package.source(),
        link,
        full_page,
        brand: texts.flathub.or(texts.written).and_then(brand),
        icon_source: icon_source(texts.flathub.or(texts.written), texts.arch, texts.snapshot),
        icon: None,
        search: search_text(name, &keywords, facts.name, &categories),
        description: texts.description(about_flatpak),
        developer: texts.developer(),
        licence: texts.licence(),
        homepage: texts.homepage(facts.homepage),
        desktop_id: texts.desktop_id(),
        flathub_id: texts.flathub.map(|component| component.id.as_str()),
        categories,
        screenshots: screenshots(&texts.preferred, texts.shot_host()),
        releases: releases(&texts.preferred, about_flatpak),
        variant_fixes,
    })
}

fn is_web_address(url: &str) -> bool {
    let url = url.trim();
    let is_web = match url.split_once("://") {
        Some((scheme, _)) => WEB_SCHEMES
            .iter()
            .any(|web| scheme.eq_ignore_ascii_case(web)),
        None => starts_with_a_host(url),
    };
    is_web && !normalized_homepage(url).is_empty()
}

fn starts_with_a_host(url: &str) -> bool {
    let start = url.split(['/', '?', '#']).next().unwrap_or_default();
    start
        .split_once(':')
        .is_none_or(|(host, port)| host.contains('.') && port.parse::<u16>().is_ok())
}

fn first_text<'a>(
    texts: &[&'a Component],
    pick: impl Fn(&'a Component) -> &'a String,
) -> Option<&'a str> {
    texts
        .iter()
        .map(|&component| pick(component).as_str())
        .find(|text| !text.is_empty())
}

fn first_list<'a>(
    texts: &[&'a Component],
    pick: impl Fn(&'a Component) -> &'a Vec<String>,
) -> Option<Vec<&'a str>> {
    texts
        .iter()
        .map(|&component| pick(component))
        .find(|list| !list.is_empty())
        .map(|list| list.iter().map(String::as_str).collect())
}

fn mentions_flatpak(text: &str) -> bool {
    let lower = text.to_lowercase();
    FLATPAK_WORDS.iter().any(|word| lower.contains(word))
}

fn is_flatpak_only(paragraph: &str, about_flatpak: bool) -> bool {
    let lower = paragraph.to_lowercase();
    mentions_flatpak(&lower)
        && (!about_flatpak || PACKAGING_MARKS.iter().any(|mark| lower.contains(mark)))
}

pub(crate) fn kept_paragraphs(paragraphs: &[String], about_flatpak: bool) -> Vec<&str> {
    let mut kept = Vec::new();
    let mut after_dropped_lead_in = false;
    for paragraph in paragraphs {
        let dropped = after_dropped_lead_in || is_flatpak_only(paragraph, about_flatpak);
        after_dropped_lead_in = dropped && paragraph.trim_end().ends_with(LEAD_IN_END);
        if !dropped {
            kept.push(paragraph.as_str());
        }
    }
    kept
}

fn brand(flathub: &Component) -> Option<Brand> {
    Some(Brand {
        light: scheme_colour(flathub, [Scheme::Light, Scheme::Any, Scheme::Dark])?,
        dark: scheme_colour(flathub, [Scheme::Dark, Scheme::Any, Scheme::Light])?,
    })
}

fn scheme_colour(flathub: &Component, preference: [Scheme; 3]) -> Option<[u8; 3]> {
    let colour = preference.into_iter().find_map(|scheme| {
        flathub
            .colours
            .iter()
            .find(|colour| colour.scheme == scheme)
    })?;
    parsed_colour(&colour.hex)
}

fn parsed_colour(hex: &str) -> Option<[u8; 3]> {
    let digits = hex.trim().strip_prefix('#')?;
    if digits.len() != 6 || !digits.is_ascii() {
        return None;
    }
    let channel = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
    Some([channel(0)?, channel(2)?, channel(4)?])
}

fn icon_source<'a>(
    remote: Option<&'a Component>,
    arch: Option<&'a Component>,
    snapshot: Option<&'a Snapshot>,
) -> Option<IconSource<'a>> {
    if let Some(url) = remote.and_then(|component| best_remote(&component.icons)) {
        return Some(IconSource::Url(url));
    }
    let cached = arch.and_then(|component| {
        component.icons.iter().find(|icon| {
            icon.kind == IconKind::Cached && icon.width == ICON_WIDTH && icon.scale == 1
        })
    });
    if let Some(cached) = cached {
        return Some(IconSource::Arch(&cached.name));
    }
    snapshot
        .and_then(|snapshot| snapshot.icon_png.as_deref())
        .map(IconSource::Png)
}

fn best_remote(icons: &[Icon]) -> Option<&str> {
    let remote = || {
        icons
            .iter()
            .filter(|icon| icon.kind == IconKind::Remote && icon.name.starts_with(HTTPS))
    };
    remote()
        .find(|icon| icon.width == ICON_WIDTH && icon.scale == 1)
        .or_else(|| remote().max_by_key(|icon| icon.width.saturating_mul(icon.scale)))
        .map(|icon| icon.name.as_str())
}

fn screenshots<'a>(texts: &[&'a Component], host: ShotHost) -> Vec<ShotContent<'a>> {
    let Some(&component) = texts
        .iter()
        .find(|component| !component.screenshots.is_empty())
    else {
        return Vec::new();
    };
    component
        .screenshots
        .iter()
        .filter_map(|shot| shot_content(shot, host))
        .take(MOST_SCREENSHOTS)
        .collect()
}

fn shot_content(shot: &Shot, host: ShotHost) -> Option<ShotContent<'_>> {
    let https = || {
        shot.images
            .iter()
            .filter(|image| image.url.starts_with(HTTPS))
    };
    let thumbnails = || https().filter(|image| image.kind == ImageKind::Thumbnail);
    let shown: &Image = thumbnails()
        .filter(|image| image.width <= SHOWN_WIDTH)
        .max_by_key(|image| image.width)
        .or_else(|| https().find(|image| image.kind == ImageKind::Source))
        .or_else(|| https().next())?;
    let hash_from = thumbnails()
        .min_by_key(|image| image.width)
        .unwrap_or(shown);
    Some(ShotContent {
        url: Cow::Borrowed(&shown.url),
        host,
        width: shown.width,
        height: shown.height,
        hash_from: &hash_from.url,
        blurhash: String::new(),
    })
}

fn releases<'a>(texts: &[&'a Component], about_flatpak: bool) -> Vec<ReleaseContent<'a>> {
    let Some(&component) = texts
        .iter()
        .find(|component| !component.releases.is_empty())
    else {
        return Vec::new();
    };
    let mut dated: Vec<ReleaseContent<'a>> = component
        .releases
        .iter()
        .filter(|release| !release.version.is_empty())
        .filter_map(|release| {
            Some(ReleaseContent {
                version: &release.version,
                date: release.date?,
                text: kept_paragraphs(&release.notes, about_flatpak).join("\n"),
            })
        })
        .collect();
    dated.sort_by_key(|release| Reverse(release.date));
    dated.truncate(MOST_RELEASES);
    dated
}

#[must_use]
pub(crate) fn search_text(
    name: &str,
    keywords: &[&str],
    package: &str,
    categories: &[&str],
) -> String {
    let mut parts: Vec<String> = vec![name.to_owned()];
    parts.extend(keywords.iter().map(|&keyword| keyword.to_owned()));
    parts.push(package.to_owned());
    let listed = Categories::of(categories);
    parts.extend(
        Category::ALL
            .into_iter()
            .filter(|&category| listed.contains(category))
            .map(|category| category.name().to_owned()),
    );
    parts.extend(
        categories
            .iter()
            .filter(|id| is_subcategory(id))
            .map(|id| sentence_case(id)),
    );
    normal_form(&parts.join(" "))
}

fn normal_form(text: &str) -> String {
    let lowered = mars_textmatch::lower(text).replace(WORD_MARKS, " ");
    let mut seen = HashSet::new();
    let words: Vec<&str> = mars_textmatch::split(&lowered)
        .into_iter()
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .filter(|word| seen.insert(*word))
        .collect();
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(paragraphs: &[&str]) -> Vec<String> {
        paragraphs.iter().map(|&text| text.to_owned()).collect()
    }

    #[test]
    fn flatpak_packaging_paragraphs_are_dropped() {
        let paragraphs = owned(&[
            "Edit photos.",
            "NOTE: This Flatpak is unofficial and not supported by the developers.",
            "This Flatpak also provides Winetricks. To use it, run:",
            "winetricks --gui",
            "Works offline.",
        ]);
        assert_eq!(
            kept_paragraphs(&paragraphs, false),
            ["Edit photos.", "Works offline."]
        );
    }

    #[test]
    fn an_app_about_flatpak_keeps_its_own_paragraphs() {
        let paragraphs = owned(&[
            "Discover and install Flatpak apps from Flathub.",
            "Due to Flatpak's sandbox, some folders are hidden.",
        ]);
        assert_eq!(
            kept_paragraphs(&paragraphs, true),
            ["Discover and install Flatpak apps from Flathub."]
        );
    }

    #[test]
    fn a_homepage_keeps_its_case_and_query_and_only_web_addresses_count() {
        let chosen = |homepages: &[&str], package: &str| {
            let components: Vec<Component> = homepages
                .iter()
                .map(|url| Component {
                    homepage: Some((*url).to_owned()),
                    ..Component::default()
                })
                .collect();
            let texts = Texts {
                flathub: None,
                arch: None,
                written: None,
                preferred: components.iter().collect(),
                snapshot: None,
                desktop: None,
            };
            texts.homepage(package)
        };
        let own = "https://example.org";
        for url in [
            "https://example.org/Projects/MyApp",
            "http://www.example.org/?page=App#top",
            "example.org/MyApp",
            "example.org:8080/x",
        ] {
            assert_eq!(chosen(&[url], own).as_deref(), Some(url));
        }
        for other in [
            "file:///etc/passwd",
            "mailto:dev@example.org",
            "tel:+4930123",
            "tel:112",
        ] {
            assert_eq!(chosen(&[other, own], "").as_deref(), Some(own));
            assert_eq!(chosen(&[other], own).as_deref(), Some(own));
            assert_eq!(chosen(&[other], "https://"), None);
        }
    }

    #[test]
    fn licences_read_as_plain_words() {
        assert_eq!(plain_licence("LicenseRef-proprietary"), "Proprietary");
        assert_eq!(
            plain_licence("GPL-3.0+ AND LGPL-3.0+"),
            "GPL 3.0 or later and LGPL 3.0 or later"
        );
    }

    #[test]
    fn search_text_holds_names_keywords_package_and_category_words() {
        let text = search_text(
            "GNU Image Manipulation Program",
            &["Photoshop"],
            "gimp",
            &["Graphics", "RasterGraphics"],
        );
        assert_eq!(
            text,
            "gnu image manipulation program photoshop gimp graphics photography raster"
        );
    }

    #[test]
    fn each_theme_takes_its_own_brand_colour_else_the_other() {
        let colour = |scheme, hex: &str| crate::appstream::Colour {
            scheme,
            hex: hex.to_owned(),
        };
        let both = Component {
            colours: vec![
                colour(Scheme::Dark, "#102030"),
                colour(Scheme::Light, "#e0f0ff"),
            ],
            ..Component::default()
        };
        assert_eq!(
            brand(&both),
            Some(Brand {
                light: [0xe0, 0xf0, 0xff],
                dark: [0x10, 0x20, 0x30],
            })
        );
        let light_only = Component {
            colours: vec![colour(Scheme::Light, "#e0f0ff")],
            ..Component::default()
        };
        assert_eq!(
            brand(&light_only),
            Some(Brand {
                light: [0xe0, 0xf0, 0xff],
                dark: [0xe0, 0xf0, 0xff],
            })
        );
    }

    #[test]
    fn brand_colours_read_six_hex_digits() {
        assert_eq!(parsed_colour("#1E3a8a"), Some([0x1e, 0x3a, 0x8a]));
        assert_eq!(parsed_colour("#abc"), None);
    }
}
