use std::borrow::Cow;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha1::{Digest, Sha1};

use super::building;
use super::catalog::{CardSource, Catalog, ReadySource};
use super::choice::{Colouring, CustomColours, PointerChoice, PointerSize};
use super::fetching::{Fetcher, Remote};
use super::hex_colour::HexColour;
use super::installing::{self, Archives, InstallError, Wanted};
use super::look::Look;
use super::places::Places;
use super::replacing;
use crate::mailbox::CmdError;
use crate::util;
use crate::util::recently_used;
use mars_fetch::http;

const CARD_MAX_BYTES: u64 = 1024 * 1024;
const MOST_LINKS_FOLLOWED: usize = 4;
const LONGEST_LINK: usize = 255;
const SVG_EXTENSION: &str = "svg";
const PNG_EXTENSION: &str = "png";
const WORK_PREFIX: &str = "pictures-";
const READY_MADE_NAMES: [[&str; 2]; 3] = [
    ["left_ptr", "default"],
    ["hand2", "pointer"],
    ["xterm", "text"],
];

pub(super) struct PictureAsk {
    pub look: Look,
    pub places: Places,
    pub fetcher: Fetcher,
}

struct Card {
    path: PathBuf,
    holds_stand_ins: bool,
}

struct Drawing {
    file: PathBuf,
    text: String,
    identity: String,
}

pub(super) fn look_asked(args: &Value, catalog: &Catalog) -> Result<Look, CmdError> {
    let theme_id = args
        .get("theme")
        .and_then(Value::as_str)
        .ok_or_else(|| CmdError::bad_request("theme: a pointer theme's id".into()))?;
    let theme = catalog
        .theme(theme_id)
        .ok_or_else(|| CmdError::not_found(format!("no pointer theme {theme_id}")))?;
    let colour_of = |key: &str| -> Result<Option<HexColour>, CmdError> {
        args.get(key)
            .map(|asked| {
                asked
                    .as_str()
                    .and_then(|text| text.parse().ok())
                    .ok_or_else(|| CmdError::bad_request(format!("{key}: a colour like #RRGGBB")))
            })
            .transpose()
    };
    let colouring = match (colour_of("fill")?, colour_of("outline")?) {
        (Some(fill), Some(outline)) => Colouring::Custom(CustomColours { fill, outline }),
        (None, None) => Colouring::Listed(match args.get("colour") {
            Some(colour) => colour
                .as_str()
                .ok_or_else(|| CmdError::bad_request("colour: a colour's id".into()))?
                .to_string(),
            None => theme.first_colour().id.clone(),
        }),
        _ => {
            return Err(CmdError::bad_request(
                "custom colours need both fill and outline".into(),
            ));
        }
    };
    if let Colouring::Listed(id) = &colouring
        && theme.colour(id).is_none()
    {
        return Err(CmdError::not_found(format!(
            "{} has no colour {id}",
            theme.name
        )));
    }
    let choice = PointerChoice {
        theme: theme.id.clone(),
        colouring,
        size: PointerSize::DEFAULT,
    };
    Look::exact(catalog, &choice)
        .ok_or_else(|| CmdError::bad_request(format!("{} has no custom colours", theme.name)))
}

pub(super) async fn pictures(ask: &PictureAsk) -> Result<Value, CmdError> {
    let cards = match ask.look.theme.card_sources(&ask.look.colour) {
        Some([arrow, hand, text]) => tokio::try_join!(
            drawn_card(ask, arrow),
            drawn_card(ask, hand),
            drawn_card(ask, text)
        )
        .map(|(arrow, hand, text)| [arrow, hand, text])?,
        None => ready_made_cards(ask).await?,
    };
    let [arrow, hand, text] = &cards;
    Ok(json!({
        "arrow": arrow.path,
        "hand": hand.path,
        "text": text.path,
        "custom": cards.iter().all(|card| card.holds_stand_ins),
    }))
}

async fn drawn_card(ask: &PictureAsk, source: CardSource) -> Result<Card, CmdError> {
    let Drawing {
        file,
        text,
        identity,
    } = match source {
        CardSource::Vendored(path) => Drawing {
            text: tokio::fs::read_to_string(&path)
                .await
                .map_err(|error| failed(&path, &error))?,
            identity: format!("{}@{}", path.display(), ask.look.theme.commit),
            file: path,
        },
        CardSource::InRepo(path) => fetched_drawing(ask, &path).await?,
    };
    let holds_stand_ins = building::holds_stand_ins(&text);
    let recolouring = ask.look.recolouring.as_ref().filter(|_| holds_stand_ins);
    let unmarked = building::without_hotspot_marker(&text);
    if recolouring.is_none() && matches!(unmarked, Cow::Borrowed(_)) {
        return Ok(Card {
            path: file,
            holds_stand_ins,
        });
    }
    let colours = recolouring.map_or_else(String::new, |recolouring| {
        format!(
            "{} {} {}",
            recolouring.fill, recolouring.outline, recolouring.ring
        )
    });
    let shown_file = ask.places.cards.join(format!(
        "{}.{SVG_EXTENSION}",
        http::hex(&Sha1::digest(format!("{identity} {colours}").as_bytes()))
    ));
    if !recently_used::touched(&shown_file) {
        let shown = match recolouring {
            Some(recolouring) => {
                building::recoloured(&unmarked, &installing::recolour_of(recolouring))
            }
            None => unmarked.into_owned(),
        };
        replacing::replaced(&shown_file, shown.into_bytes())
            .await
            .map_err(|error| CmdError::new("failed", error.to_string()))?;
    }
    Ok(Card {
        path: shown_file,
        holds_stand_ins,
    })
}

async fn fetched_drawing(ask: &PictureAsk, path: &str) -> Result<Drawing, CmdError> {
    let mut path = path.to_string();
    for _ in 0..=MOST_LINKS_FOLLOWED {
        let url = ask.look.theme.raw_file(&path);
        let remote = Remote::kept_in(&ask.places.cards, &url, SVG_EXTENSION, CARD_MAX_BYTES);
        let file = ask
            .fetcher
            .fetched(remote)
            .await
            .map_err(|failure| installing::not_fetched(failure, &ask.look.theme.name))?;
        let text = tokio::fs::read_to_string(&file)
            .await
            .map_err(|error| failed(&file, &error))?;
        let Some(target) = link_target(&text) else {
            return Ok(Drawing {
                file,
                text,
                identity: url,
            });
        };
        path = linked_path(&path, target)
            .ok_or_else(|| CmdError::new("failed", format!("{path} links outside the repo")))?;
    }
    Err(CmdError::new(
        "failed",
        format!("{path}: too many links in a row"),
    ))
}

#[must_use]
pub(super) fn link_target(text: &str) -> Option<&str> {
    let target = text.trim();
    let plain =
        !target.is_empty() && target.len() <= LONGEST_LINK && !target.contains(['<', '\n', '\r']);
    plain.then_some(target)
}

#[must_use]
pub(super) fn linked_path(from: &str, target: &str) -> Option<String> {
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            name => parts.push(name),
        }
    }
    Some(parts.join("/"))
}

async fn ready_made_cards(ask: &PictureAsk) -> Result<[Card; 3], CmdError> {
    let ready_identity = match &ask.look.colour.ready {
        ReadySource::Release { url, path } => format!("{url}#{path}"),
        ReadySource::InRepo { path } => format!("{}#{path}", ask.look.theme.repo_archive()),
        ReadySource::Local { .. } => format!("{}#{}", ask.look.theme.id, ask.look.theme.commit),
    };
    let files = READY_MADE_NAMES.map(|names| {
        let described = format!("{ready_identity}#{}", names[0]);
        ask.places.cards.join(format!(
            "{}.{PNG_EXTENSION}",
            http::hex(&Sha1::digest(described.as_bytes()))
        ))
    });
    if !files.iter().all(|file| recently_used::touched(file)) {
        made_from_ready_files(ask, &files).await?;
    }
    Ok(files.map(|path| Card {
        path,
        holds_stand_ins: false,
    }))
}

async fn made_from_ready_files(ask: &PictureAsk, files: &[PathBuf; 3]) -> Result<(), CmdError> {
    let work = ask
        .places
        .work
        .join(format!("{WORK_PREFIX}{}", util::random_hex()));
    let archives = Archives {
        fetcher: &ask.fetcher,
        folder: &ask.places.archives,
        theme: &ask.look.theme.name,
    };
    let unpacked =
        installing::colour_unpacked(&archives, &ask.look, Wanted::ReadyOnly, &work).await;
    let drawn = match unpacked {
        Ok(unpacked) => tokio::task::spawn_blocking(move || pictures_drawn(&unpacked.ready))
            .await
            .map_err(InstallError::from)
            .and_then(|drawn| drawn),
        Err(error) => Err(error),
    };
    if let Err(error) = tokio::fs::remove_dir_all(&work).await {
        log::debug!("{}: {error}", work.display());
    }
    for (file, png) in files.iter().zip(drawn?) {
        replacing::replaced(file, png)
            .await
            .map_err(|error| CmdError::new("failed", error.to_string()))?;
    }
    Ok(())
}

fn pictures_drawn(ready: &Path) -> Result<Vec<Vec<u8>>, InstallError> {
    let mut pictures = Vec::new();
    let arrow = READY_MADE_NAMES[0];
    for names in READY_MADE_NAMES {
        let xcursor = names
            .iter()
            .chain(&arrow)
            .map(|name| ready.join(name))
            .find(|candidate| candidate.is_file() && super::local::inside(candidate, ready))
            .ok_or_else(|| InstallError::NoReadyShape {
                folder: ready.to_path_buf(),
                shape: names[0],
            })?;
        pictures.push(building::largest_png(&xcursor)?);
    }
    Ok(pictures)
}

fn failed(path: &Path, error: &std::io::Error) -> CmdError {
    CmdError::new("failed", format!("{}: {error}", path.display()))
}
