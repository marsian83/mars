use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, json};

use super::finds::{self, Find};
use super::ocr::{self, Word};
use super::picture::{Picture, PixelArea, whole};
use super::resample::Filter;
use super::shot::{Area, Shot};

const THUMB_HEIGHT: usize = 96;
const THUMB_WIDEST: f64 = 2.5;
const WORDS_PAD: f64 = 6.0;
const QUERY_MOST_CHARS: usize = 300;
const LENS_GLYPH: &str = "\u{f0977}";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Area,
    Words,
}

pub(super) struct Selection {
    pub id: u64,
    pub kind: Kind,
    pub picture: Arc<Picture>,
    pub thumb: PathBuf,
    pub thumb_ready: bool,
    pub query: String,
    pub reading: bool,
    pub text: String,
    pub error: Option<String>,
    pub meta: String,
    pub codes: Vec<String>,
}

#[must_use]
pub(super) fn thumb_aspect(picture: &Picture) -> f64 {
    let aspect = picture.width.max(1) as f64 / picture.height.max(1) as f64;
    aspect.clamp(1.0 / THUMB_WIDEST, THUMB_WIDEST)
}

#[must_use]
pub(super) fn thumbnail(picture: &Picture) -> Picture {
    let aspect = thumb_aspect(picture);
    let kept_width = whole((picture.height as f64 * aspect).round()).clamp(1, picture.width.max(1));
    let kept_height =
        whole((picture.width as f64 / aspect).round()).clamp(1, picture.height.max(1));
    let start = picture.crop(PixelArea {
        left: 0,
        top: 0,
        right: kept_width,
        bottom: kept_height,
    });
    let width = whole((THUMB_HEIGHT as f64 * aspect).round()).max(1);
    start.resized(width, THUMB_HEIGHT, Filter::Bicubic)
}

#[must_use]
pub(super) fn words_area(shot: &Shot, words: &[Word]) -> Area {
    let left = words.iter().map(|w| w.x).fold(f64::INFINITY, f64::min) - WORDS_PAD;
    let top = words.iter().map(|w| w.y).fold(f64::INFINITY, f64::min) - WORDS_PAD;
    let right = words
        .iter()
        .map(Word::right)
        .fold(f64::NEG_INFINITY, f64::max)
        + WORDS_PAD;
    let bottom = words
        .iter()
        .map(Word::bottom)
        .fold(f64::NEG_INFINITY, f64::max)
        + WORDS_PAD;
    let (left, top) = (left.max(0.0), top.max(0.0));
    Area {
        x: left,
        y: top,
        w: right.min(shot.width) - left,
        h: bottom.min(shot.height) - top,
    }
}

#[must_use]
pub(super) fn inside(area: Area, x: f64, y: f64) -> bool {
    x >= area.x && x <= area.x + area.w && y >= area.y && y <= area.y + area.h
}

#[must_use]
pub(super) fn single_line(text: &str, most_chars: usize) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").chars().take(most_chars).collect()
}

fn words_meta(count: usize) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} word{plural}")
}

pub(super) struct Chosen {
    pub id: u64,
    pub picture: Picture,
    pub thumb: PathBuf,
}

impl Selection {
    #[must_use]
    pub(super) fn of_words(chosen: Chosen, words: &[Word]) -> Selection {
        let text = ocr::text_of(words);
        Selection {
            id: chosen.id,
            kind: Kind::Words,
            picture: Arc::new(chosen.picture),
            thumb: chosen.thumb,
            thumb_ready: false,
            query: single_line(&text, QUERY_MOST_CHARS),
            reading: false,
            meta: words_meta(words.len()),
            text,
            error: None,
            codes: Vec::new(),
        }
    }

    #[must_use]
    pub(super) fn of_area(chosen: Chosen, known: &[Word], codes: Vec<String>) -> Selection {
        Selection {
            id: chosen.id,
            kind: Kind::Area,
            picture: Arc::new(chosen.picture),
            thumb: chosen.thumb,
            thumb_ready: false,
            query: String::new(),
            reading: true,
            text: ocr::text_of(known),
            error: None,
            meta: String::new(),
            codes,
        }
    }

    fn size(&self) -> String {
        format!("{}×{}", self.picture.width, self.picture.height)
    }

    pub(super) fn read(&mut self, found: Result<Vec<Word>, String>) {
        self.reading = false;
        let size = self.size();
        match found {
            Ok(words) if !words.is_empty() => {
                self.meta = format!("{} · {size} · {}", words_meta(words.len()), ocr::LANGUAGES);
                self.text = ocr::text_of(&words);
            }
            Ok(_) => self.meta = format!("{size} · {}", ocr::LANGUAGES),
            Err(error) => {
                self.meta = format!("{size} · {}", ocr::LANGUAGES);
                if self.text.is_empty() {
                    self.error = Some(error);
                }
            }
        }
    }

    pub(super) fn add_codes(&mut self, found: Vec<String>) {
        for code in found {
            if !self.codes.contains(&code) {
                self.codes.push(code);
            }
        }
    }

    fn finds(&self) -> Vec<Find> {
        finds::finds_in(&self.text, &self.codes)
    }

    #[must_use]
    pub(super) fn json(&self) -> Value {
        let empty = if self.reading {
            "Reading text…".to_string()
        } else {
            format!("No text found. Try {LENS_GLYPH} Lens to search the image.")
        };
        let finds: Vec<Value> = self.finds().iter().map(Find::json).collect();
        let thumb = if self.thumb_ready {
            self.thumb.to_string_lossy().into_owned()
        } else {
            String::new()
        };
        json!({
            "id": self.id,
            "kind": match self.kind { Kind::Area => "area", Kind::Words => "words" },
            "thumb": thumb,
            "thumbAspect": thumb_aspect(&self.picture),
            "query": self.query,
            "reading": self.reading,
            "text": self.text,
            "empty": self.error.clone().unwrap_or(empty),
            "failed": self.error.is_some(),
            "meta": self.meta,
            "finds": finds,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: usize, height: usize) -> Picture {
        Picture {
            width,
            height,
            rgb: vec![0; width * height * 3],
        }
    }

    fn word(text: &str) -> Word {
        Word {
            text: text.to_string(),
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
            line: ocr::TextLine {
                block: 1,
                paragraph: 1,
                line: 1,
            },
        }
    }

    #[test]
    fn an_area_counts_one_word_as_one_word() {
        let meta_of = |words: Vec<Word>| {
            let chosen = Chosen {
                id: 1,
                picture: picture(120, 40),
                thumb: PathBuf::new(),
            };
            let mut area = Selection::of_area(chosen, &[], Vec::new());
            area.read(Ok(words));
            area.meta
        };
        assert!(meta_of(vec![word("Hello")]).starts_with("1 word · 120×40"));
        assert!(meta_of(vec![word("Hello"), word("there")]).starts_with("2 words · 120×40"));
    }

    #[test]
    fn a_thumbnail_keeps_the_shape_up_to_a_limit() {
        let wide = thumbnail(&picture(400, 100));
        assert_eq!((wide.width, wide.height), (240, THUMB_HEIGHT));
        let square = thumbnail(&picture(50, 50));
        assert_eq!((square.width, square.height), (THUMB_HEIGHT, THUMB_HEIGHT));
        let tall = thumbnail(&picture(100, 1000));
        assert_eq!((tall.width, tall.height), (38, THUMB_HEIGHT));
    }
}
