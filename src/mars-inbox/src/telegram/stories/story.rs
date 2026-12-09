use grammers_tl_types::{self as tl, Deserializable};

use crate::store::{self, status};
use crate::telegram::{format, sync};

pub(super) fn story_id(poster: &str, story: i32) -> String {
    format!("{poster}:{story}")
}

pub(super) fn parse_id(id: &str) -> Option<(&str, i32)> {
    let (poster, story) = id.rsplit_once(':')?;
    sync::peer_id(poster)?;
    Some((poster, story.parse().ok()?))
}

#[derive(Debug, PartialEq)]
pub(super) struct Story {
    pub(super) id: String,
    pub(super) sender: String,
    pub(super) from_me: bool,
    pub(super) ts: i64,
    pub(super) expires: i64,
    pub(super) kind: &'static str,
    pub(super) text: String,
    pub(super) seen: bool,
}

impl Story {
    pub(super) fn status(&self) -> u32 {
        if self.seen {
            status::READ
        } else {
            status::SENT
        }
    }
}

pub(super) fn kind_of(media: &tl::enums::MessageMedia) -> Option<&'static str> {
    match media {
        tl::enums::MessageMedia::Photo(photo) if photo.photo.is_some() => Some("image"),
        tl::enums::MessageMedia::Document(document) => match &document.document {
            Some(tl::enums::Document::Document(document))
                if document
                    .attributes
                    .iter()
                    .any(|a| matches!(a, tl::enums::DocumentAttribute::Video(_))) =>
            {
                Some("video")
            }
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn media_of(media: &tl::enums::MessageMedia) -> Option<i64> {
    match media {
        tl::enums::MessageMedia::Photo(photo) => match &photo.photo {
            Some(tl::enums::Photo::Photo(photo)) => Some(photo.id),
            _ => None,
        },
        tl::enums::MessageMedia::Document(document) => match &document.document {
            Some(tl::enums::Document::Document(document)) => Some(document.id),
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn shape(
    poster: &str,
    me: &str,
    read_up_to: i32,
    item: &tl::types::StoryItem,
) -> Option<Story> {
    let kind = kind_of(&item.media)?;
    let from_me = poster == me;
    let caption = item.caption.as_deref().unwrap_or_default();
    Some(Story {
        id: story_id(poster, item.id),
        sender: poster.to_string(),
        from_me,
        ts: i64::from(item.date),
        expires: i64::from(item.expire_date),
        kind,
        text: store::labelled(
            if kind == "video" { "Video" } else { "Photo" },
            &format::marked(caption, item.entities.as_deref().unwrap_or_default()),
        ),
        seen: !from_me && item.id <= read_up_to,
    })
}

pub(super) fn decode(raw: &[u8]) -> Option<tl::types::StoryItem> {
    match tl::enums::StoryItem::from_bytes(raw).ok()? {
        tl::enums::StoryItem::Item(item) => Some(*item),
        _ => None,
    }
}

pub(super) fn number_of(item: &tl::enums::StoryItem) -> Option<i32> {
    match item {
        tl::enums::StoryItem::Item(item) => Some(item.id),
        tl::enums::StoryItem::Skipped(item) => Some(item.id),
        tl::enums::StoryItem::Deleted(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::{item, photo, video};
    use super::*;
    use grammers_tl_types::Serializable;

    #[test]
    fn ids_name_the_poster_and_the_story() {
        assert_eq!(story_id("12345", 7), "12345:7");
        assert_eq!(parse_id("12345:7"), Some(("12345", 7)));
        assert_eq!(parse_id("-1001234567890:3"), Some(("-1001234567890", 3)));
        assert_eq!(parse_id("12345"), None);
        assert_eq!(parse_id("12345:x"), None);
        assert_eq!(parse_id("someone:3"), None);
    }

    #[test]
    fn a_photo_story_up_to_the_read_mark_is_seen() {
        let story = shape("12345", "999", 4, &item(4, photo(), Some("At the lake"))).unwrap();
        assert_eq!(
            story,
            Story {
                id: "12345:4".into(),
                sender: "12345".into(),
                from_me: false,
                ts: 1_000,
                expires: 87_400,
                kind: "image",
                text: "Photo: At the lake".into(),
                seen: true,
            }
        );
        assert_eq!(story.status(), status::READ);
        let later = shape("12345", "999", 4, &item(5, photo(), None)).unwrap();
        assert!(!later.seen);
        assert_eq!(later.status(), status::SENT);
        assert_eq!(later.text, "Photo");
    }

    #[test]
    fn ours_are_never_unseen_or_seen() {
        let ours = shape("999", "999", 0, &item(2, video(), None)).unwrap();
        assert!(ours.from_me);
        assert!(!ours.seen);
        assert_eq!(ours.kind, "video");
        assert_eq!(ours.sender, "999");
    }

    #[test]
    fn captions_keep_their_styles_as_marks() {
        let mut styled = item(1, photo(), Some("big news"));
        styled.entities = Some(vec![
            tl::types::MessageEntityBold {
                offset: 0,
                length: 3,
            }
            .into(),
        ]);
        assert_eq!(
            shape("1", "2", 0, &styled).unwrap().text,
            "Photo: *big* news"
        );
    }

    #[test]
    fn what_the_strip_cant_show_is_left_out() {
        let unsupported = item(1, tl::enums::MessageMedia::Unsupported, None);
        assert!(shape("1", "2", 0, &unsupported).is_none());
        let no_photo = tl::types::MessageMediaPhoto {
            spoiler: false,
            live_photo: false,
            photo: None,
            ttl_seconds: None,
            video: None,
        };
        assert!(shape("1", "2", 0, &item(1, no_photo.into(), None)).is_none());
    }

    #[test]
    fn a_kept_story_reads_back() {
        let kept = tl::enums::StoryItem::from(item(9, photo(), Some("hi"))).to_bytes();
        let back = decode(&kept).unwrap();
        assert_eq!((back.id, back.caption.as_deref()), (9, Some("hi")));
        assert!(
            decode(
                &tl::enums::StoryItem::Deleted(tl::types::StoryItemDeleted { id: 9 }).to_bytes()
            )
            .is_none()
        );
    }

    #[test]
    fn listed_numbers_include_the_skipped_but_not_the_deleted() {
        let skipped = tl::types::StoryItemSkipped {
            close_friends: false,
            live: false,
            id: 3,
            date: 0,
            expire_date: 0,
        };
        assert_eq!(number_of(&skipped.into()), Some(3));
        assert_eq!(
            number_of(&tl::types::StoryItemDeleted { id: 4 }.into()),
            None
        );
        assert_eq!(number_of(&item(5, photo(), None).into()), Some(5));
    }

    #[test]
    fn a_story_names_the_file_it_shows() {
        assert_eq!(media_of(&video()), Some(8));
        assert_eq!(media_of(&photo()), None);
    }
}
