use super::types::{Settings, WindowsSetting};

pub const SOLID: &str = "solid";

impl WindowsSetting {
    fn made_solid(&self) -> WindowsSetting {
        WindowsSetting {
            glass: Some(SOLID.into()),
            glass_focused: None,
            glass_others: None,
            glass_blur: None,
            glass_darken: None,
            glass_bend: None,
            glass_rim: None,
            panel_glass: Some(SOLID.into()),
            panel_ground: None,
            panel_darken: None,
            panel_bend: None,
            panel_rim: None,
            panel_edge: None,
            ..self.clone()
        }
    }
}

impl Settings {
    #[must_use]
    pub fn windows_in_effect(&self) -> WindowsSetting {
        if self.accessibility.reduce_transparency {
            self.windows.made_solid()
        } else {
            self.windows.clone()
        }
    }

    #[must_use]
    pub fn browser_is_translucent(&self) -> bool {
        self.browser.follow_theme
            && self.browser.translucent
            && !self.accessibility.reduce_transparency
    }
}

#[cfg(test)]
mod tests {
    use super::super::types::{AccessibilitySetting, BrowserSetting};
    use super::*;

    fn clear_and_bent(reduce_transparency: bool) -> Settings {
        Settings {
            windows: WindowsSetting {
                spacing: Some("roomy".into()),
                solid_apps: Some("mpv".into()),
                glass: Some("custom".into()),
                glass_focused: Some(70),
                glass_rim: Some(true),
                panel_glass: Some("follow".into()),
                panel_ground: Some(30),
                panel_edge: Some(60),
                ..WindowsSetting::default()
            },
            accessibility: AccessibilitySetting {
                reduce_transparency,
                ..AccessibilitySetting::default()
            },
            ..Settings::default()
        }
    }

    #[test]
    fn the_windows_choices_are_in_effect_as_they_are_until_transparency_is_reduced() {
        let settings = clear_and_bent(false);
        assert_eq!(settings.windows_in_effect(), settings.windows);
    }

    #[test]
    fn reduced_transparency_changes_only_the_glass() {
        assert_eq!(
            clear_and_bent(true).windows_in_effect(),
            WindowsSetting {
                spacing: Some("roomy".into()),
                solid_apps: Some("mpv".into()),
                glass: Some("solid".into()),
                panel_glass: Some("solid".into()),
                ..WindowsSetting::default()
            }
        );
    }

    #[test]
    fn a_browser_is_translucent_only_with_the_theme_and_without_reduced_transparency() {
        for (follow_theme, translucent, reduce_transparency, expected) in [
            (true, true, false, true),
            (true, true, true, false),
            (false, true, false, false),
            (true, false, false, false),
        ] {
            let settings = Settings {
                browser: BrowserSetting {
                    follow_theme,
                    translucent,
                    ..BrowserSetting::default()
                },
                ..clear_and_bent(reduce_transparency)
            };
            assert_eq!(settings.browser_is_translucent(), expected);
        }
    }
}
