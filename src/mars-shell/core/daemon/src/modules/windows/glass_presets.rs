use std::fs;

use toml_edit::{DocumentMut, Item};

use super::glass::Look;
use super::panel_look::PanelLook;
use crate::modules::theme::settings_file::SOLID;

const SHIPPED_FILE: &str = "hypr/glass-presets.toml";
const FROSTED: &str = "frosted";
const CLEAR: &str = "clear";

const FROSTED_WINDOWS: Look = Look {
    focused: 93,
    others: 84,
    blur: 90,
    darken: 0,
    bend: 0,
    rim: false,
};
const FROSTED_PANELS: PanelLook = PanelLook {
    ground: 85,
    darken: 0,
    bend: 0,
    rim: false,
};
const ALL_FROSTED: GlassPresets = GlassPresets {
    windows: Presets {
        solid: FROSTED_WINDOWS,
        frosted: FROSTED_WINDOWS,
        clear: FROSTED_WINDOWS,
    },
    panels: Presets {
        solid: FROSTED_PANELS,
        frosted: FROSTED_PANELS,
        clear: FROSTED_PANELS,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Presets<T> {
    pub solid: T,
    pub frosted: T,
    pub clear: T,
}

impl<T: Copy> Presets<T> {
    pub(super) fn all(&self) -> [(&'static str, T); 3] {
        [
            (SOLID, self.solid),
            (FROSTED, self.frosted),
            (CLEAR, self.clear),
        ]
    }

    pub(super) fn named(&self, name: &str) -> Option<T> {
        self.all()
            .into_iter()
            .find(|(preset_name, _)| *preset_name == name)
            .map(|(_, look)| look)
    }

    fn read(kind: &Item, look: fn(&Item) -> Option<T>) -> Option<Presets<T>> {
        Some(Presets {
            solid: look(kind.get(SOLID)?)?,
            frosted: look(kind.get(FROSTED)?)?,
            clear: look(kind.get(CLEAR)?)?,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct GlassPresets {
    pub windows: Presets<Look>,
    pub panels: Presets<PanelLook>,
}

impl GlassPresets {
    #[must_use]
    pub(super) fn shipped() -> GlassPresets {
        let path = mars_prefix::share().join(SHIPPED_FILE);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                log::warn!(
                    "windows: no shipped glass presets in {}: {error}; every preset reads as \
                     Frosted",
                    path.display()
                );
                return ALL_FROSTED;
            }
        };
        GlassPresets::read(&text).unwrap_or_else(|| {
            log::warn!(
                "windows: a glass preset or one of its numbers is missing in {}; every preset \
                 reads as Frosted",
                path.display()
            );
            ALL_FROSTED
        })
    }

    fn read(text: &str) -> Option<GlassPresets> {
        let document: DocumentMut = text.parse().ok()?;
        Some(GlassPresets {
            windows: Presets::read(document.get("windows")?, window_look)?,
            panels: Presets::read(document.get("panels")?, panel_look)?,
        })
    }
}

fn integer(preset: &Item, key: &str) -> Option<i64> {
    preset.get(key)?.as_integer()
}

fn flag(preset: &Item, key: &str) -> Option<bool> {
    preset.get(key)?.as_bool()
}

fn window_look(preset: &Item) -> Option<Look> {
    Some(Look {
        focused: integer(preset, "focused")?,
        others: integer(preset, "others")?,
        blur: integer(preset, "blur")?,
        darken: integer(preset, "darken")?,
        bend: integer(preset, "bend")?,
        rim: flag(preset, "rim")?,
    })
}

fn panel_look(preset: &Item) -> Option<PanelLook> {
    Some(PanelLook {
        ground: integer(preset, "ground")?,
        darken: integer(preset, "darken")?,
        bend: integer(preset, "bend")?,
        rim: flag(preset, "rim")?,
    })
}

#[cfg(test)]
const IN_THE_REPO: &str = include_str!("../../../../../../../hypr/.config/hypr/glass-presets.toml");

#[cfg(test)]
pub(super) fn in_the_repo() -> GlassPresets {
    GlassPresets::read(IN_THE_REPO).expect("the repo's glass presets are whole, as a test checks")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_presets_in_the_repo_are_whole_and_frosted_is_the_last_resort() {
        let shipped = GlassPresets::read(IN_THE_REPO).unwrap();
        assert_eq!(shipped.windows.frosted, FROSTED_WINDOWS);
        assert_eq!(shipped.panels.frosted, FROSTED_PANELS);
        assert_eq!(shipped.panels.clear.ground, 10);
        assert_eq!(shipped.panels.named("custom"), None);
    }

    #[test]
    fn a_preset_missing_a_number_is_not_read() {
        let without_rim = IN_THE_REPO.replacen("rim = true", "", 1);
        assert_eq!(GlassPresets::read(&without_rim), None);
        let text_ground = IN_THE_REPO.replacen("ground = 85", "ground = \"85\"", 1);
        assert_eq!(GlassPresets::read(&text_ground), None);
    }
}
