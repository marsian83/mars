use serde_json::Value;

use super::zero_icon::ZeroIcon;
use crate::modules::theme::settings_file::{BAR_NUMBERING, BAR_ZERO_ICON};

pub(super) const FROM_ZERO: &str = "from_zero";
pub(super) const FROM_ONE: &str = "from_one";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Numbering {
    FromZero { zero_label: &'static str },
    FromOne,
}

impl Default for Numbering {
    fn default() -> Numbering {
        Numbering::of_bar(None)
    }
}

impl Numbering {
    #[must_use]
    pub fn of_bar(bar: Option<&Value>) -> Numbering {
        let text = |key: &str| bar.and_then(|bar| bar.get(key)).and_then(Value::as_str);
        if text(BAR_NUMBERING) == Some(FROM_ONE) {
            return Numbering::FromOne;
        }
        Numbering::FromZero {
            zero_label: ZeroIcon::in_effect(text(BAR_ZERO_ICON)).glyph,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn no_bar_topic_yet_numbers_from_zero_with_the_book() {
        assert_eq!(
            Numbering::default(),
            Numbering::FromZero {
                zero_label: "\u{f405}"
            }
        );
    }

    #[test]
    fn the_bar_topic_names_the_numbering_and_the_zero_icon() {
        let bar = json!({"numbering": "from_zero", "zero_icon": "zero"});
        assert_eq!(
            Numbering::of_bar(Some(&bar)),
            Numbering::FromZero { zero_label: "0" }
        );
        let bar = json!({"numbering": "from_one", "zero_icon": "zero"});
        assert_eq!(Numbering::of_bar(Some(&bar)), Numbering::FromOne);
    }
}
