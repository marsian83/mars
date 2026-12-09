use super::kitchen::Kitchen;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Item {
    Emoji(usize),
    Kao(usize),
    Mix { partner: usize, path: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SectionKind {
    Emoji,
    Kao,
    Mix,
}

impl SectionKind {
    #[must_use]
    pub(crate) fn name(self) -> &'static str {
        match self {
            SectionKind::Emoji => "emoji",
            SectionKind::Kao => "kao",
            SectionKind::Mix => "mix",
        }
    }
}

pub(crate) struct Section {
    pub title: String,
    pub kind: SectionKind,
    pub items: Vec<Item>,
}

impl Section {
    pub(super) fn new(title: &str, kind: SectionKind, items: Vec<Item>) -> Section {
        Section {
            title: title.to_string(),
            kind,
            items,
        }
    }

    pub(super) fn of_emoji(title: &str, emoji: impl IntoIterator<Item = usize>) -> Section {
        Section::new(
            title,
            SectionKind::Emoji,
            emoji.into_iter().map(Item::Emoji).collect(),
        )
    }

    pub(super) fn of_kaomoji(title: &str, kaomoji: impl IntoIterator<Item = usize>) -> Section {
        Section::new(
            title,
            SectionKind::Kao,
            kaomoji.into_iter().map(Item::Kao).collect(),
        )
    }
}

pub(crate) struct Asked<'query> {
    pub tab: &'query str,
    pub terms: &'query [String],
    pub kitchen: Option<&'query Kitchen>,
    pub base: Option<usize>,
}

pub(crate) struct Suggestion {
    pub id: String,
    pub glyph: String,
    pub name: String,
}
