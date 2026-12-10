use std::fs;
use std::io;
use std::path::PathBuf;

use harfrust::Font;
use thiserror::Error;

use super::data::Emoji;
use super::one_glyph;
use crate::util::fontconfig;
use crate::util::fontconfig::ResolvedFace;

const EMOJI_FAMILY: &str = "emoji";
const EMOJI_LANGUAGE: &str = "und-zsye";

#[derive(Debug, Error)]
enum ReadFontError {
    #[error("{}: {source}", file.display())]
    Unreadable { file: PathBuf, source: io::Error },
    #[error("{}: no font the shaper can read at index {index_in_file}", file.display())]
    NotAFont { file: PathBuf, index_in_file: u32 },
}

pub(super) async fn system_emoji_face() -> Option<ResolvedFace> {
    let face = match fontconfig::resolved_face(EMOJI_FAMILY).await {
        Ok(face) => face,
        Err(error) => {
            log::warn!(
                "emoji: every emoji is offered, fontconfig couldn't say which the emoji font is: {error}"
            );
            return None;
        }
    };
    if !face.has_language(EMOJI_LANGUAGE) {
        log::info!("emoji: every emoji is offered, the system has no emoji font");
        return None;
    }
    Some(face)
}

fn font_of(face: &ResolvedFace) -> Result<Font, ReadFontError> {
    let data = fs::read(&face.file).map_err(|source| ReadFontError::Unreadable {
        file: face.file.clone(),
        source,
    })?;
    Font::new(data, face.index_in_file).ok_or_else(|| ReadFontError::NotAFont {
        file: face.file.clone(),
        index_in_file: face.index_in_file,
    })
}

#[must_use]
pub(super) fn drawable(listed: Vec<Emoji>, face: Option<&ResolvedFace>) -> Vec<Emoji> {
    let Some(face) = face else {
        return listed;
    };
    match font_of(face) {
        Ok(font) => one_glyph::drawn_whole(listed, &font),
        Err(error) => {
            log::warn!("emoji: every emoji is offered, the emoji font couldn't be read: {error}");
            listed
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::modules::emoji::data;

    const ROWS: &str = "\u{1f600}\tsmileys-emotion\tface-smiling\tgrinning face\tsmile\t\n\
        \u{1f431}\tanimals-nature\tanimal-mammal\tcat face\tcat\t\n";

    fn emoji_face_in(file: &Path) -> ResolvedFace {
        format!("{EMOJI_LANGUAGE}\n{}\n0", file.display())
            .parse()
            .unwrap()
    }

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../daemon/tests/fixtures/emoji")
            .join(name)
    }

    fn names(emoji: &[Emoji]) -> Vec<&str> {
        emoji.iter().map(|emoji| emoji.name.as_str()).collect()
    }

    #[test]
    fn a_readable_emoji_font_trims_the_list_to_what_it_draws() {
        let face = emoji_face_in(&fixture("few-emoji.ttf"));
        let drawn = drawable(data::load_emoji(ROWS), Some(&face));
        assert_eq!(names(&drawn), ["grinning face"]);
    }

    #[test]
    fn with_no_known_face_every_emoji_is_offered() {
        let offered = drawable(data::load_emoji(ROWS), None);
        assert_eq!(names(&offered), ["grinning face", "cat face"]);
    }

    #[test]
    fn a_font_file_missing_or_not_a_font_offers_every_emoji() {
        for file in [fixture("missing.ttf"), fixture("few_emoji_font.py")] {
            let face = emoji_face_in(&file);
            let offered = drawable(data::load_emoji(ROWS), Some(&face));
            assert_eq!(
                names(&offered),
                ["grinning face", "cat face"],
                "{}",
                file.display()
            );
        }
    }
}
