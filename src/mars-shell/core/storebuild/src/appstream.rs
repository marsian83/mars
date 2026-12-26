use std::borrow::Cow;
use std::io::BufRead;
use std::io::BufReader;
use std::mem;
use std::time::Duration;
use std::time::SystemTime;

use flate2::bufread::MultiGzDecoder;
use quick_xml::Reader;
use quick_xml::events::BytesStart;
use quick_xml::events::Event;
use quick_xml::events::attributes::AttrError;

const APP_KINDS: [&str; 2] = ["desktop-application", "desktop"];
const LIST_ITEM_MARK: &str = "• ";
const SECONDS_PER_DAY: u64 = 86_400;

#[derive(Debug, thiserror::Error)]
pub(crate) enum AppstreamError {
    #[error("reading the catalog XML: {0}")]
    Xml(#[from] quick_xml::Error),
    #[error("reading an XML attribute: {0}")]
    Attribute(#[from] AttrError),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum IconKind {
    Remote,
    Cached,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Icon {
    pub(crate) kind: IconKind,
    pub(crate) width: u32,
    pub(crate) scale: u32,
    pub(crate) name: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ImageKind {
    Source,
    Thumbnail,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Image {
    pub(crate) kind: ImageKind,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) url: String,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub(crate) struct Shot {
    pub(crate) images: Vec<Image>,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub(crate) struct Release {
    pub(crate) version: String,
    pub(crate) date: Option<SystemTime>,
    pub(crate) notes: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Scheme {
    Light,
    Dark,
    Any,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Colour {
    pub(crate) scheme: Scheme,
    pub(crate) hex: String,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub(crate) struct Component {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) summary: String,
    pub(crate) desktop_ids: Vec<String>,
    pub(crate) homepage: Option<String>,
    pub(crate) packages: Vec<String>,
    pub(crate) developer: Option<String>,
    pub(crate) licence: Option<String>,
    pub(crate) description: Vec<String>,
    pub(crate) categories: Vec<String>,
    pub(crate) keywords: Vec<String>,
    pub(crate) icons: Vec<Icon>,
    pub(crate) screenshots: Vec<Shot>,
    pub(crate) releases: Vec<Release>,
    pub(crate) colours: Vec<Colour>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Field {
    Id,
    Name,
    Summary,
    DesktopId,
    Homepage,
    Package,
    Licence,
    Developer,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Target {
    Field(Field),
    Paragraph,
    ListItem,
    Category,
    Keyword,
    Icon {
        kind: IconKind,
        width: u32,
        scale: u32,
    },
    Image {
        kind: ImageKind,
        width: u32,
        height: u32,
    },
    ReleaseNote(NoteKind),
    Colour(Scheme),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum NoteKind {
    Paragraph,
    ListItem,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Collecting {
    target: Target,
    depth: usize,
}

impl Component {
    fn fill(&mut self, field: Field, text: String) {
        match field {
            Field::Id => self.id = text,
            Field::Name => self.name = text,
            Field::Summary => self.summary = text,
            Field::DesktopId => self.desktop_ids.push(text),
            Field::Homepage => self.homepage = Some(text),
            Field::Package => self.packages.push(text),
            Field::Licence => self.licence = Some(text),
            Field::Developer => {
                self.developer.get_or_insert(text);
            }
        }
    }
}

#[derive(Default)]
struct OpenComponent {
    component: Component,
    path: Vec<Vec<u8>>,
    collecting: Option<Collecting>,
    text: String,
    list: Vec<String>,
}

impl OpenComponent {
    fn enter(&mut self, start: &BytesStart<'_>) -> Result<(), AppstreamError> {
        self.path.push(start.name().as_ref().to_vec());
        if self.collecting.is_some() {
            return Ok(());
        }
        let path: Vec<&[u8]> = self.path.iter().map(Vec::as_slice).collect();
        let target = match path.as_slice() {
            [b"screenshots", b"screenshot"] => {
                self.component.screenshots.push(Shot::default());
                None
            }
            [b"releases", b"release"] => {
                self.component.releases.push(release_of(start)?);
                None
            }
            _ => target_of(&path, start)?,
        };
        if let Some(target) = target {
            self.collecting = Some(Collecting {
                target,
                depth: self.path.len(),
            });
            self.text.clear();
        }
        Ok(())
    }

    fn leave(&mut self) {
        let depth = self.path.len();
        if let Some(collecting) = self.collecting.take_if(|open| open.depth == depth) {
            let text = collapsed(&self.text);
            self.finish(collecting.target, text);
        }
        let closes_list = matches!(
            self.path.as_slice(),
            [parent, list] if parent == b"description" && (list == b"ul" || list == b"ol")
        );
        if closes_list && !self.list.is_empty() {
            let items = mem::take(&mut self.list);
            self.component.description.push(items.join("\n"));
        }
        self.path.pop();
    }

    fn finish(&mut self, target: Target, text: String) {
        if text.is_empty() {
            return;
        }
        let component = &mut self.component;
        match target {
            Target::Field(field) => component.fill(field, text),
            Target::Paragraph => component.description.push(text),
            Target::ListItem => self.list.push(format!("{LIST_ITEM_MARK}{text}")),
            Target::Category => component.categories.push(text),
            Target::Keyword => component.keywords.push(text),
            Target::Icon { kind, width, scale } => component.icons.push(Icon {
                kind,
                width,
                scale,
                name: text,
            }),
            Target::Image {
                kind,
                width,
                height,
            } => {
                if let Some(shot) = component.screenshots.last_mut() {
                    shot.images.push(Image {
                        kind,
                        width,
                        height,
                        url: text,
                    });
                }
            }
            Target::ReleaseNote(kind) => {
                if let Some(release) = component.releases.last_mut() {
                    release.notes.push(match kind {
                        NoteKind::Paragraph => text,
                        NoteKind::ListItem => format!("{LIST_ITEM_MARK}{text}"),
                    });
                }
            }
            Target::Colour(scheme) => component.colours.push(Colour { scheme, hex: text }),
        }
    }
}

pub(crate) fn desktop_apps(gzipped: &[u8]) -> Result<Vec<Component>, AppstreamError> {
    apps_in(BufReader::new(MultiGzDecoder::new(gzipped)))
}

pub(crate) fn metainfo_app(xml: &[u8]) -> Result<Option<Component>, AppstreamError> {
    Ok(apps_in(xml)?.into_iter().next())
}

fn apps_in<R: BufRead>(source: R) -> Result<Vec<Component>, AppstreamError> {
    let mut reader = Reader::from_reader(source);
    let mut buffer = Vec::new();
    let mut skipped = Vec::new();
    let mut apps = Vec::new();
    let mut open: Option<OpenComponent> = None;
    loop {
        buffer.clear();
        let event = reader.read_event_into(&mut buffer)?;
        let Some(inside) = open.as_mut() else {
            match event {
                Event::Eof => return Ok(apps),
                Event::Start(start) if start.name().as_ref() == b"component" => {
                    if is_app(&start)? {
                        open = Some(OpenComponent::default());
                    } else {
                        skip(&mut reader, &start, &mut skipped)?;
                    }
                }
                _ => {}
            }
            continue;
        };
        match event {
            Event::Eof => return Ok(apps),
            Event::Start(start) => {
                if attribute(&start, "xml:lang")?.is_some() {
                    skip(&mut reader, &start, &mut skipped)?;
                } else {
                    inside.enter(&start)?;
                }
            }
            Event::Empty(start) if attribute(&start, "xml:lang")?.is_none() => {
                inside.enter(&start)?;
                inside.leave();
            }
            Event::Text(text) if inside.collecting.is_some() => {
                inside.text.push_str(&text.unescape()?);
            }
            Event::CData(text) if inside.collecting.is_some() => {
                inside.text.push_str(&String::from_utf8_lossy(&text));
            }
            Event::End(_) if inside.path.is_empty() => {
                if let Some(finished) = open.take() {
                    apps.push(finished.component);
                }
            }
            Event::End(_) => inside.leave(),
            _ => {}
        }
    }
}

fn skip<R: BufRead>(
    reader: &mut Reader<R>,
    start: &BytesStart<'_>,
    skipped: &mut Vec<u8>,
) -> Result<(), AppstreamError> {
    let end = start.to_end().into_owned();
    reader.read_to_end_into(end.name(), skipped)?;
    skipped.clear();
    Ok(())
}

fn is_app(start: &BytesStart<'_>) -> Result<bool, AppstreamError> {
    let kind = attribute(start, "type")?;
    Ok(kind.is_some_and(|kind| APP_KINDS.contains(&kind.as_ref())))
}

fn target_of(path: &[&[u8]], start: &BytesStart<'_>) -> Result<Option<Target>, AppstreamError> {
    let kind = attribute(start, "type")?;
    let field = |field| Some(Target::Field(field));
    Ok(match (path, kind.as_deref()) {
        ([b"id"], _) => field(Field::Id),
        ([b"name"], _) => field(Field::Name),
        ([b"summary"], _) => field(Field::Summary),
        ([b"project_license"], _) => field(Field::Licence),
        ([b"developer_name"] | [b"developer", b"name"], _) => field(Field::Developer),
        ([b"launchable"], Some("desktop-id")) => field(Field::DesktopId),
        ([b"url"], Some("homepage")) => field(Field::Homepage),
        ([b"pkgname"], _) => field(Field::Package),
        ([b"description", b"p"], _) => Some(Target::Paragraph),
        ([b"description", b"ul" | b"ol", b"li"], _) => Some(Target::ListItem),
        ([b"categories", b"category"], _) => Some(Target::Category),
        ([b"keywords", b"keyword"], _) => Some(Target::Keyword),
        ([b"icon"], Some(kind @ ("remote" | "cached"))) => Some(Target::Icon {
            kind: if kind == "remote" {
                IconKind::Remote
            } else {
                IconKind::Cached
            },
            width: number_attribute(start, "width")?,
            scale: number_attribute(start, "scale")?.max(1),
        }),
        ([b"screenshots", b"screenshot", b"image"], kind) => Some(Target::Image {
            kind: if kind == Some("thumbnail") {
                ImageKind::Thumbnail
            } else {
                ImageKind::Source
            },
            width: number_attribute(start, "width")?,
            height: number_attribute(start, "height")?,
        }),
        ([b"releases", b"release", b"description", b"p"], _) => {
            Some(Target::ReleaseNote(NoteKind::Paragraph))
        }
        (
            [
                b"releases",
                b"release",
                b"description",
                b"ul" | b"ol",
                b"li",
            ],
            _,
        ) => Some(Target::ReleaseNote(NoteKind::ListItem)),
        ([b"branding", b"color"], Some("primary")) => {
            let scheme = match attribute(start, "scheme_preference")?.as_deref() {
                Some("light") => Scheme::Light,
                Some("dark") => Scheme::Dark,
                _ => Scheme::Any,
            };
            Some(Target::Colour(scheme))
        }
        _ => None,
    })
}

fn release_of(start: &BytesStart<'_>) -> Result<Release, AppstreamError> {
    let stamped = attribute(start, "timestamp")?
        .and_then(|seconds| seconds.trim().parse::<u64>().ok())
        .map(|seconds| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds));
    let date = match stamped {
        Some(date) => Some(date),
        None => attribute(start, "date")?.and_then(|date| date_of(&date)),
    };
    Ok(Release {
        version: attribute(start, "version")?
            .map(Cow::into_owned)
            .unwrap_or_default(),
        date,
        notes: Vec::new(),
    })
}

fn date_of(text: &str) -> Option<SystemTime> {
    let day = text.get(..10)?;
    let mut parts = day.split('-').map(str::parse::<i64>);
    let (Some(Ok(year)), Some(Ok(month)), Some(Ok(day_of_month))) =
        (parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    if !(1..=12).contains(&month) || !(1..=31).contains(&day_of_month) {
        return None;
    }
    let days = u64::try_from(days_from_civil(year, month, day_of_month)).ok()?;
    Some(SystemTime::UNIX_EPOCH + Duration::from_secs(days * SECONDS_PER_DAY))
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn collapsed(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ")
}

fn number_attribute(start: &BytesStart<'_>, name: &str) -> Result<u32, AppstreamError> {
    Ok(attribute(start, name)?
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(0))
}

fn attribute<'a>(
    start: &'a BytesStart<'_>,
    name: &str,
) -> Result<Option<Cow<'a, str>>, AppstreamError> {
    let Some(found) = start.try_get_attribute(name)? else {
        return Ok(None);
    };
    Ok(Some(found.unescape_value()?))
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::Compression;
    use flate2::write::GzEncoder;

    use super::*;

    const CATALOG: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<components version="0.8" origin="flathub">
  <component type="desktop-application">
    <id>org.example.Notes</id>
    <name>Notes &amp; Lists</name>
    <name xml:lang="fr">Notes et listes</name>
    <summary>Keep notes</summary>
    <developer><name>Alice</name></developer>
    <project_license>GPL-3.0+</project_license>
    <description>
      <p>Write <em>notes</em>
      fast.</p>
      <ul><li>Lists</li><li>Tags</li></ul>
    </description>
    <description xml:lang="fr"><p>Écrire</p></description>
    <categories><category>Office</category><category>TextEditor</category></categories>
    <icon type="remote" width="128" height="128">https://example.org/notes.png</icon>
    <screenshots>
      <screenshot type="default">
        <image type="source" width="1920" height="1080">https://example.org/1.png</image>
        <image type="thumbnail" width="224" height="126">https://example.org/1_224.png</image>
      </screenshot>
    </screenshots>
    <releases>
      <release version="1.1" date="2026-11-02"><description><p>Faster</p></description></release>
      <release version="1.0" timestamp="86400"/>
    </releases>
    <branding><color type="primary" scheme_preference="light">#aabbcc</color></branding>
    <launchable type="desktop-id">org.example.Notes.desktop</launchable>
    <url type="bugtracker">https://example.org/bugs</url>
    <url type="homepage">https://example.org/notes</url>
    <pkgname>notes</pkgname>
  </component>
  <component type="runtime">
    <id>org.example.Platform</id>
    <name>Platform</name>
  </component>
</components>"#;

    fn expected_notes() -> Component {
        Component {
            id: "org.example.Notes".to_owned(),
            name: "Notes & Lists".to_owned(),
            summary: "Keep notes".to_owned(),
            desktop_ids: vec!["org.example.Notes.desktop".to_owned()],
            homepage: Some("https://example.org/notes".to_owned()),
            packages: vec!["notes".to_owned()],
            developer: Some("Alice".to_owned()),
            licence: Some("GPL-3.0+".to_owned()),
            description: vec!["Write notes fast.".to_owned(), "• Lists\n• Tags".to_owned()],
            categories: vec!["Office".to_owned(), "TextEditor".to_owned()],
            keywords: Vec::new(),
            icons: vec![Icon {
                kind: IconKind::Remote,
                width: 128,
                scale: 1,
                name: "https://example.org/notes.png".to_owned(),
            }],
            screenshots: vec![Shot {
                images: vec![
                    Image {
                        kind: ImageKind::Source,
                        width: 1920,
                        height: 1080,
                        url: "https://example.org/1.png".to_owned(),
                    },
                    Image {
                        kind: ImageKind::Thumbnail,
                        width: 224,
                        height: 126,
                        url: "https://example.org/1_224.png".to_owned(),
                    },
                ],
            }],
            releases: vec![
                Release {
                    version: "1.1".to_owned(),
                    date: Some(SystemTime::UNIX_EPOCH + Duration::from_hours(498_216)),
                    notes: vec!["Faster".to_owned()],
                },
                Release {
                    version: "1.0".to_owned(),
                    date: Some(SystemTime::UNIX_EPOCH + Duration::from_hours(24)),
                    notes: Vec::new(),
                },
            ],
            colours: vec![Colour {
                scheme: Scheme::Light,
                hex: "#aabbcc".to_owned(),
            }],
        }
    }

    #[test]
    fn reads_the_unlocalized_top_level_fields_of_desktop_apps_only() {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(CATALOG.as_bytes()).unwrap();
        let apps = desktop_apps(&encoder.finish().unwrap()).unwrap();
        assert_eq!(apps, [expected_notes()]);
    }

    #[test]
    fn a_metainfo_file_gives_its_one_app() {
        let metainfo = r#"<?xml version="1.0" encoding="UTF-8" ?>
<component type="desktop-application">
  <id>net.example.Browser</id>
  <name>Browser</name>
  <summary>Look at websites</summary>
  <screenshots>
    <screenshot type="default">
      <image
            >https://example.net/lead.png</image>
    </screenshot>
  </screenshots>
</component>"#
            .as_bytes();
        let app = metainfo_app(metainfo).unwrap().unwrap();
        assert_eq!(app.id, "net.example.Browser");
        assert_eq!(app.summary, "Look at websites");
        assert_eq!(
            app.screenshots[0].images[0].url,
            "https://example.net/lead.png"
        );
    }

    #[test]
    fn a_file_with_no_app_gives_none() {
        let addon = br#"<component type="addon"><id>x</id></component>"#;
        assert_eq!(metainfo_app(addon).unwrap(), None);
    }
}
