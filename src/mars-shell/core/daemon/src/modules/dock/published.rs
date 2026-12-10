use super::lineup::DockApp;

#[derive(Debug, Default)]
pub(super) struct Published {
    last: Option<(bool, Vec<DockApp>)>,
}

impl Published {
    #[must_use]
    pub(super) fn keep_if_new(&mut self, shown: bool, apps: &[DockApp]) -> bool {
        let unchanged = self
            .last
            .as_ref()
            .is_some_and(|(was_shown, were)| *was_shown == shown && were == apps);
        if unchanged {
            return false;
        }
        self.last = Some((shown, apps.to_vec()));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, pinned: bool) -> DockApp {
        DockApp {
            id: id.into(),
            name: id.into(),
            icon: String::new(),
            pinned,
            windows: Vec::new(),
        }
    }

    #[test]
    fn the_first_row_is_new_and_the_same_row_again_is_not() {
        let mut published = Published::default();
        let row = [app("zen", true), app("mpv", false)];
        assert!(published.keep_if_new(true, &row));
        assert!(!published.keep_if_new(true, &row));
        assert!(!published.keep_if_new(true, &row.clone()));
    }

    #[test]
    fn showing_hiding_or_any_change_in_the_row_is_new() {
        let mut published = Published::default();
        let row = [app("zen", true)];
        assert!(published.keep_if_new(true, &row));
        assert!(published.keep_if_new(false, &row));
        assert!(published.keep_if_new(false, &[app("zen", false)]));
        assert!(published.keep_if_new(false, &[]));
        assert!(!published.keep_if_new(false, &[]));
    }
}
