use serde_json::{Value, json};

use crate::modules::theme::choice::Choice;
use crate::modules::theme::settings_file::{
    LAYOUT, SCROLLING_FOCUS, TILING_NEW_WINDOW, WindowsSetting,
};

const LAYOUTS: Choice = Choice {
    key: LAYOUT,
    names: &["tiling", "scrolling", "floating"],
    default: "tiling",
};
const NEW_WINDOW_SIDES: Choice = Choice {
    key: TILING_NEW_WINDOW,
    names: &["after", "before"],
    default: "after",
};
const COLUMN_FOCUSES: Choice = Choice {
    key: SCROLLING_FOCUS,
    names: &["fit", "centre"],
    default: "fit",
};
pub(super) const CHOICES: [Choice; 3] = [LAYOUTS, NEW_WINDOW_SIDES, COLUMN_FOCUSES];

#[must_use]
pub(super) fn published(chosen: &WindowsSetting, float_installed: bool) -> Value {
    json!({
        "choice": LAYOUTS.in_effect(chosen.layout.as_deref()),
        "tiling_new_window": NEW_WINDOW_SIDES.in_effect(chosen.tiling_new_window.as_deref()),
        "scrolling_focus": COLUMN_FOCUSES.in_effect(chosen.scrolling_focus.as_deref()),
        "floating_snap": chosen.floating_snap.unwrap_or(true),
        "float_installed": float_installed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_in_the_file_reads_as_tiling_after_fit_and_snapping_as_the_lua_reads_it() {
        let layout = published(&WindowsSetting::default(), false);
        assert_eq!(
            layout,
            json!({
                "choice": "tiling",
                "tiling_new_window": "after",
                "scrolling_focus": "fit",
                "floating_snap": true,
                "float_installed": false,
            })
        );
    }

    #[test]
    fn an_unknown_word_in_the_file_reads_as_the_default() {
        let saved = WindowsSetting {
            layout: Some("stacking".into()),
            tiling_new_window: Some("left".into()),
            scrolling_focus: Some("center".into()),
            ..WindowsSetting::default()
        };
        let layout = published(&saved, true);
        assert_eq!(layout["choice"], "tiling");
        assert_eq!(layout["tiling_new_window"], "after");
        assert_eq!(layout["scrolling_focus"], "fit");
        assert_eq!(layout["float_installed"], true);
    }

    #[test]
    fn each_saved_choice_is_published_as_it_is() {
        let saved = WindowsSetting {
            layout: Some("scrolling".into()),
            tiling_new_window: Some("before".into()),
            scrolling_focus: Some("centre".into()),
            floating_snap: Some(false),
            ..WindowsSetting::default()
        };
        let layout = published(&saved, false);
        assert_eq!(layout["choice"], "scrolling");
        assert_eq!(layout["tiling_new_window"], "before");
        assert_eq!(layout["scrolling_focus"], "centre");
        assert_eq!(layout["floating_snap"], false);
    }
}
