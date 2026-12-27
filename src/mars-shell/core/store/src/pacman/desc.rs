pub(super) use mars_pacman::desc::{DamagedDesc, missing, sections};

#[derive(Clone, Copy, Default, Debug)]
pub(super) struct Span {
    start: usize,
    end: usize,
}

#[derive(Default)]
pub(super) struct TextPool {
    all: String,
}

impl TextPool {
    pub(super) fn keep(&mut self, value: &str) -> Span {
        let start = self.all.len();
        self.all.push_str(value);
        Span {
            start,
            end: self.all.len(),
        }
    }

    #[must_use]
    pub(super) fn text(&self, span: Span) -> &str {
        &self.all[span.start..span.end]
    }

    pub(super) fn shrink_to_fit(&mut self) {
        self.all.shrink_to_fit();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pool_gives_back_what_it_kept() {
        let mut pool = TextPool::default();
        let first = pool.keep("firefox");
        let second = pool.keep("libacl.so=1-64\nlibfoo");
        assert_eq!(pool.text(first), "firefox");
        assert_eq!(pool.text(second).lines().count(), 2);
    }
}
