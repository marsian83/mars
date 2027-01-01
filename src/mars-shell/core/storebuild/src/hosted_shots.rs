use std::borrow::Cow;
use std::collections::BTreeMap;
use std::collections::HashSet;
use std::fmt::Write;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;

use mars_fetch::http::HttpErr;
use sha2::Digest;
use sha2::Sha256;

use crate::blurhash;
use crate::content::AppContent;
use crate::content::SHOWN_WIDTH;
use crate::content::ShotContent;
use crate::content::ShotHost;
use crate::media::GoneShot;
use crate::media::image_bytes;
use crate::media::in_parallel;
use crate::picture::Picture;

const TABLE: &str = "hosted-shots.tsv";
const FOLDER: &str = "shots";
const SHOT_URL: &str = "https://raw.githubusercontent.com/marsian83/mars-store-data/main/shots/";
const JPEG_SUFFIX: &str = ".jpg";
const PART_SUFFIX: &str = ".part";
const NAME_BYTES: usize = 16;
const HASH_SIDE: usize = 32;
const GONE_STATUSES: [u16; 2] = [404, 410];

#[derive(Clone, PartialEq, Eq, Debug)]
struct Hosted {
    file: String,
    width: u32,
    height: u32,
    blurhash: String,
}

enum Hosting {
    Hosted(Hosted),
    Gone,
    Failed,
}

pub(crate) struct HostedShots {
    folder: PathBuf,
    table: PathBuf,
    hosted: BTreeMap<String, Hosted>,
}

impl HostedShots {
    pub(crate) fn load(cache: &Path) -> HostedShots {
        let table = cache.join(TABLE);
        let text = fs::read_to_string(&table).unwrap_or_default();
        let hosted = text.lines().filter_map(table_row).collect();
        HostedShots {
            folder: cache.join(FOLDER),
            table,
            hosted,
        }
    }

    pub(crate) fn fill(&mut self, apps: &mut [AppContent<'_>]) -> io::Result<Vec<GoneShot>> {
        fs::create_dir_all(&self.folder)?;
        let wanted: HashSet<&str> = ours(apps)
            .map(|shot| shot.hash_from)
            .filter(|url| !self.is_hosted(url))
            .collect();
        let wanted: Vec<String> = wanted.into_iter().map(str::to_owned).collect();
        let results = in_parallel(&wanted, |url| self.hosting(url));
        let mut gone = HashSet::new();
        for (url, result) in wanted.into_iter().zip(results) {
            match result {
                Hosting::Hosted(hosted) => {
                    self.hosted.insert(url, hosted);
                }
                Hosting::Gone => {
                    self.hosted.remove(&url);
                    gone.insert(url);
                }
                Hosting::Failed => {
                    self.hosted.remove(&url);
                }
            }
        }
        let mut report = Vec::new();
        for app in apps.iter_mut() {
            let id = &app.id;
            app.screenshots.retain_mut(|shot| {
                if shot.host == ShotHost::Upstream {
                    return true;
                }
                if gone.contains(shot.hash_from) {
                    report.push(GoneShot {
                        app: id.clone(),
                        url: shot.hash_from.to_owned(),
                    });
                }
                let Some(hosted) = self.hosted.get(shot.hash_from) else {
                    return false;
                };
                shot.url = Cow::Owned(format!("{SHOT_URL}{}", hosted.file));
                shot.width = hosted.width;
                shot.height = hosted.height;
                hosted.blurhash.clone_into(&mut shot.blurhash);
                true
            });
        }
        Ok(report)
    }

    fn is_hosted(&self, url: &str) -> bool {
        self.hosted
            .get(url)
            .is_some_and(|hosted| self.folder.join(&hosted.file).exists())
    }

    fn hosting(&self, url: &str) -> Hosting {
        let bytes = match image_bytes(url) {
            Ok(bytes) => bytes,
            Err(HttpErr::Status(status)) if GONE_STATUSES.contains(&status) => {
                return Hosting::Gone;
            }
            Err(error) => {
                log::warn!("screenshot {url}: {error}");
                return Hosting::Failed;
            }
        };
        match self.stored(url, &bytes) {
            Ok(hosted) => Hosting::Hosted(hosted),
            Err(error) => {
                log::warn!("screenshot {url}: {error:#}");
                Hosting::Failed
            }
        }
    }

    fn stored(&self, url: &str, bytes: &[u8]) -> anyhow::Result<Hosted> {
        let shown = Picture::decoded(bytes)?.shrunk(widen(SHOWN_WIDTH));
        let part = self
            .folder
            .join(format!("{}{PART_SUFFIX}", content_name(url.as_bytes())));
        jpeg_still(&shown).save_jpeg(&part)?;
        let jpeg = fs::read(&part)?;
        let file = format!("{}{JPEG_SUFFIX}", content_name(&jpeg));
        fs::rename(&part, self.folder.join(&file))?;
        Ok(Hosted {
            file,
            width: u32::try_from(shown.width)?,
            height: u32::try_from(shown.height)?,
            blurhash: blurhash::blurhash(&shown.shrunk(HASH_SIDE)),
        })
    }

    pub(crate) fn save(&self, apps: &[AppContent<'_>]) -> io::Result<()> {
        let used = self.used(apps);
        let mut table = String::new();
        let mut files = HashSet::new();
        for (url, hosted) in &used {
            writeln!(
                table,
                "{url}\t{}\t{}\t{}\t{}",
                hosted.file, hosted.width, hosted.height, hosted.blurhash
            )
            .expect("writing to a String never fails");
            files.insert(hosted.file.as_str());
        }
        fs::write(&self.table, table)?;
        for entry in fs::read_dir(&self.folder)? {
            let entry = entry?;
            if !files.contains(entry.file_name().to_string_lossy().as_ref()) {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }

    pub(crate) fn publish(&self, apps: &[AppContent<'_>], out: &Path) -> io::Result<()> {
        let folder = out.join(FOLDER);
        fs::create_dir_all(&folder)?;
        for hosted in self.used(apps).values() {
            fs::copy(self.folder.join(&hosted.file), folder.join(&hosted.file))?;
        }
        Ok(())
    }

    fn used(&self, apps: &[AppContent<'_>]) -> BTreeMap<&str, &Hosted> {
        let urls: HashSet<&str> = ours(apps).map(|shot| shot.hash_from).collect();
        self.hosted
            .iter()
            .filter(|(url, _)| urls.contains(url.as_str()))
            .map(|(url, hosted)| (url.as_str(), hosted))
            .collect()
    }
}

fn ours<'s, 'a: 's>(apps: &'s [AppContent<'a>]) -> impl Iterator<Item = &'s ShotContent<'a>> {
    apps.iter()
        .flat_map(|app| &app.screenshots)
        .filter(|shot| shot.host == ShotHost::Ours)
}

fn table_row(line: &str) -> Option<(String, Hosted)> {
    let fields: Vec<&str> = line.split('\t').collect();
    let [url, file, width, height, blurhash] = <[&str; 5]>::try_from(fields).ok()?;
    Some((
        url.to_owned(),
        Hosted {
            file: file.to_owned(),
            width: width.parse().ok()?,
            height: height.parse().ok()?,
            blurhash: blurhash.to_owned(),
        },
    ))
}

fn content_name(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut name = String::with_capacity(NAME_BYTES * 2);
    for byte in &digest[..NAME_BYTES] {
        write!(name, "{byte:02x}").expect("writing to a String never fails");
    }
    name
}

fn jpeg_still(picture: &Picture) -> mars_picture::Picture {
    mars_picture::Picture {
        width: picture.width,
        height: picture.height,
        channels: mars_picture::Channels::Rgba,
        samples: picture.rgba.clone(),
    }
}

fn widen(value: u32) -> usize {
    usize::try_from(value).expect("usize holds every u32 on Linux targets")
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::process;
    use std::time::SystemTime;

    use mars_store_catalog::Link;
    use mars_store_catalog::Popularity;
    use mars_store_catalog::Source;

    use super::*;

    const REFUSED_WITHOUT_ASKING: &str = "http://127.0.0.1/a.png";

    fn app_with_shot(url: &str) -> AppContent<'_> {
        AppContent {
            id: "net.example.Viewer".to_owned(),
            name: "Viewer",
            summary: "",
            package: "viewer",
            version: "1.0-1",
            changed: SystemTime::UNIX_EPOCH,
            popularity: Popularity::default(),
            source: Source::Repo,
            link: Link::Curated,
            full_page: true,
            brand: None,
            icon_source: None,
            icon: None,
            search: String::new(),
            description: Vec::new(),
            developer: None,
            licence: None,
            homepage: None,
            desktop_id: None,
            flathub_id: None,
            categories: Vec::new(),
            screenshots: vec![ShotContent {
                url: Cow::Borrowed(url),
                host: ShotHost::Ours,
                width: 0,
                height: 0,
                hash_from: url,
                blurhash: String::new(),
            }],
            releases: Vec::new(),
            variant_fixes: Vec::new(),
        }
    }

    #[test]
    fn a_kept_screenshot_whose_file_is_gone_is_left_out_when_it_cannot_be_fetched() {
        let cache = env::temp_dir().join(format!("mars-hosted-shots-{}", process::id()));
        fs::create_dir_all(&cache).unwrap();
        let row = format!("{REFUSED_WITHOUT_ASKING}\tgone.jpg\t1248\t673\tLEHV6n");
        fs::write(cache.join(TABLE), row).unwrap();
        let mut hosted = HostedShots::load(&cache);
        let mut apps = [app_with_shot(REFUSED_WITHOUT_ASKING)];
        hosted.fill(&mut apps).unwrap();
        assert!(apps[0].screenshots.is_empty());
        hosted.publish(&apps, &cache.join("out")).unwrap();
        fs::remove_dir_all(&cache).unwrap();
    }

    #[test]
    fn a_table_row_reads_back_what_save_writes() {
        let row = "https://example.net/a.png\tab12.jpg\t1248\t673\tLEHV6n";
        let (url, hosted) = table_row(row).expect("the row is whole");
        assert_eq!(url, "https://example.net/a.png");
        assert_eq!(hosted.file, "ab12.jpg");
        assert_eq!((hosted.width, hosted.height), (1248, 673));
        assert_eq!(table_row("https://example.net/a.png\tab12.jpg"), None);
    }

    #[test]
    fn a_content_name_is_sixteen_bytes_of_hex() {
        let name = content_name(b"screenshot");
        assert_eq!(name.len(), NAME_BYTES * 2);
        assert!(name.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_eq!(name, content_name(b"screenshot"));
    }
}
