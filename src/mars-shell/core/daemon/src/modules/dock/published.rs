use serde_json::{Value, json};

use super::lineup::DockApp;

#[derive(Debug, Default)]
pub(super) struct Published {
    last: Option<(bool, Vec<DockApp>, Vec<String>)>,
}

impl Published {
    #[must_use]
    pub(super) fn new_state(
        &mut self,
        shown: bool,
        apps: &[DockApp],
        pinned: &[String],
    ) -> Option<Value> {
        let unchanged = self.last.as_ref().is_some_and(|(was_shown, were, kept)| {
            *was_shown == shown && were == apps && kept == pinned
        });
        if unchanged {
            return None;
        }
        self.last = Some((shown, apps.to_vec(), pinned.to_vec()));
        Some(json!({"shown": shown, "apps": apps, "pinned": pinned}))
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
        assert!(published.new_state(true, &row, &[]).is_some());
        assert_eq!(published.new_state(true, &row, &[]), None);
        assert_eq!(published.new_state(true, &row.clone(), &[]), None);
    }

    #[test]
    fn showing_hiding_or_any_change_in_the_row_is_new() {
        let mut published = Published::default();
        let row = [app("zen", true)];
        assert!(published.new_state(true, &row, &[]).is_some());
        assert!(published.new_state(false, &row, &[]).is_some());
        assert!(
            published
                .new_state(false, &[app("zen", false)], &[])
                .is_some()
        );
        assert!(published.new_state(false, &[], &[]).is_some());
        assert_eq!(published.new_state(false, &[], &[]), None);
    }

    #[test]
    fn a_kept_app_is_told_while_the_dock_is_hidden_and_its_row_stays() {
        let mut published = Published::default();
        let row = [app("zen", true)];
        let kept = |ids: &[&str]| ids.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert!(published.new_state(false, &row, &kept(&["zen"])).is_some());
        let state = published
            .new_state(false, &row, &kept(&["zen", "gone"]))
            .unwrap();
        assert_eq!(state["pinned"], json!(["zen", "gone"]));
        assert_eq!(state["apps"][0]["id"], "zen");
        assert_eq!(
            published.new_state(false, &row, &kept(&["zen", "gone"])),
            None
        );
    }
}
