#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Plain,
    Strong,
    Quiet,
    Danger,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Piece {
    pub(crate) text: String,
    pub(crate) tone: Tone,
}

impl Piece {
    #[must_use]
    pub(crate) fn new(text: &str, tone: Tone) -> Self {
        Self {
            text: text.to_owned(),
            tone,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Flow {
    Wrap,
    KeepEnd,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Para {
    pub(crate) indent: u16,
    pub(crate) hang: u16,
    pub(crate) pieces: Vec<Piece>,
    pub(crate) flow: Flow,
    pub(crate) cursor: Option<usize>,
}

impl Para {
    #[must_use]
    pub(crate) fn text(text: &str, tone: Tone) -> Self {
        Self::of(vec![Piece::new(text, tone)])
    }

    #[must_use]
    pub(crate) fn of(pieces: Vec<Piece>) -> Self {
        Self {
            indent: 0,
            hang: 0,
            pieces,
            flow: Flow::Wrap,
            cursor: None,
        }
    }

    #[must_use]
    pub(crate) fn indented(mut self, indent: u16) -> Self {
        self.indent = indent;
        self
    }

    #[must_use]
    pub(crate) fn hanging(mut self, hang: u16) -> Self {
        self.hang = hang;
        self
    }

    #[must_use]
    pub(crate) fn field(mut self, cursor: Option<usize>) -> Self {
        self.flow = Flow::KeepEnd;
        self.cursor = cursor;
        self
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) paras: Vec<Para>,
    pub(crate) focused: bool,
}

impl Row {
    #[must_use]
    pub(crate) fn of(paras: Vec<Para>) -> Self {
        Self {
            paras,
            focused: false,
        }
    }

    #[must_use]
    pub(crate) fn text(text: &str, tone: Tone) -> Self {
        Self::of(vec![Para::text(text, tone)])
    }

    #[must_use]
    pub(crate) fn blank() -> Self {
        Self::of(vec![Para::text("", Tone::Plain)])
    }

    #[must_use]
    pub(crate) fn focused_if(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Hint {
    pub(crate) key: &'static str,
    pub(crate) label: String,
    pub(crate) on: bool,
}

impl Hint {
    #[must_use]
    pub(crate) fn new(key: &'static str, label: &str) -> Self {
        Self {
            key,
            label: label.to_owned(),
            on: true,
        }
    }

    #[must_use]
    pub(crate) fn on_if(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Status {
    pub(crate) text: String,
    pub(crate) tone: Tone,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Page {
    pub(crate) title: String,
    pub(crate) line: String,
    pub(crate) rows: Vec<Row>,
    pub(crate) picture: Vec<String>,
    pub(crate) status: Option<Status>,
    pub(crate) hints: Vec<Hint>,
    pub(crate) next: Option<Hint>,
    pub(crate) dots: Option<Dots>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Dots {
    pub(crate) at: usize,
    pub(crate) count: usize,
}
