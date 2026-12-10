use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;

use thiserror::Error;
use toml_edit::TomlError;

use crate::modules::fonts::text_size::TextSize;

#[derive(Debug, Error)]
pub(in crate::modules) enum SettingsError {
    #[error("{}: {source}", path.display())]
    Io { path: PathBuf, source: io::Error },
    #[error("{} isn't TOML: {source}", path.display())]
    Broken { path: PathBuf, source: TomlError },
    #[error("{}: {name} isn't a table", path.display())]
    NotATable { path: PathBuf, name: String },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::modules) struct ThemeChoice {
    pub scheme: Option<String>,
    pub accent: Option<String>,
}

pub(in crate::modules) const DEFAULT_STRENGTH: f64 = 0.85;

#[derive(Clone, Debug, PartialEq)]
pub(in crate::modules) struct WallpaperSetting {
    pub file: Option<PathBuf>,
    pub original: Option<PathBuf>,
    pub origin: Option<String>,
    pub made_for: Option<String>,
    pub strength: f64,
    pub favourites: BTreeMap<String, Vec<String>>,
    pub follow: bool,
}

impl Default for WallpaperSetting {
    fn default() -> WallpaperSetting {
        WallpaperSetting {
            file: None,
            original: None,
            origin: None,
            made_for: None,
            strength: DEFAULT_STRENGTH,
            favourites: BTreeMap::new(),
            follow: true,
        }
    }
}

pub(super) const DEFAULT_SOUND_VOLUME: f64 = 0.7;

#[derive(Clone, Debug, PartialEq)]
pub(in crate::modules) struct SoundsSetting {
    pub theme: Option<String>,
    pub notifications_volume: f64,
    pub system_volume: f64,
    pub picks: BTreeMap<String, String>,
}

impl Default for SoundsSetting {
    fn default() -> SoundsSetting {
        SoundsSetting {
            theme: None,
            notifications_volume: DEFAULT_SOUND_VOLUME,
            system_volume: DEFAULT_SOUND_VOLUME,
            picks: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::modules) struct BrowserSetting {
    pub follow_theme: bool,
    pub translucent: bool,
    pub sites: bool,
    pub site: BTreeMap<String, bool>,
}

impl Default for BrowserSetting {
    fn default() -> BrowserSetting {
        BrowserSetting {
            follow_theme: true,
            translucent: true,
            sites: true,
            site: BTreeMap::new(),
        }
    }
}

impl BrowserSetting {
    #[must_use]
    pub(in crate::modules) fn site_on(&self, id: &str) -> bool {
        self.site.get(id).copied().unwrap_or(true)
    }
}

pub(super) const DEFAULT_RENDER_SCALE: f64 = 0.67;

#[derive(Clone, Debug, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each one is a switch of its own on the Settings page"
)]
pub(in crate::modules) struct GameModeSetting {
    pub hold_notifications: bool,
    pub mute_clicks: bool,
    pub keep_awake: bool,
    pub performance_on_battery: bool,
    pub upscale: bool,
    pub render_scale: f64,
    pub overlay: bool,
}

impl Default for GameModeSetting {
    fn default() -> GameModeSetting {
        GameModeSetting {
            hold_notifications: true,
            mute_clicks: true,
            keep_awake: true,
            performance_on_battery: false,
            upscale: false,
            render_scale: DEFAULT_RENDER_SCALE,
            overlay: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::modules) struct FontChoice {
    pub id: String,
    pub family: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::modules) struct FontsSetting {
    pub text: Option<FontChoice>,
    pub code: Option<FontChoice>,
    pub size: TextSize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::modules) struct CameraChoice {
    pub preset: Option<String>,
    pub fps: Option<i64>,
    pub values: BTreeMap<String, i64>,
    pub flags: BTreeMap<String, bool>,
}

impl CameraChoice {
    #[must_use]
    pub(in crate::modules) fn is_empty(&self) -> bool {
        *self == CameraChoice::default()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::modules) struct CameraSetting {
    pub flat: CameraChoice,
    pub cameras: BTreeMap<String, CameraChoice>,
    pub selected: Option<String>,
    pub presets: BTreeMap<String, BTreeMap<String, i64>>,
    pub order: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::modules) struct WindowsSetting {
    pub press: bool,
    pub throw: bool,
    pub throw_carry: Option<String>,
    pub focus_follows_pointer: bool,
    pub spacing: Option<String>,
    pub layout: Option<String>,
    pub tiling_new_window: Option<String>,
    pub scrolling_focus: Option<String>,
    pub floating_snap: Option<bool>,
    pub glass: Option<String>,
    pub glass_focused: Option<i64>,
    pub glass_others: Option<i64>,
    pub glass_blur: Option<i64>,
    pub glass_darken: Option<i64>,
    pub glass_bend: Option<i64>,
    pub glass_rim: Option<bool>,
    pub solid_apps: Option<String>,
    pub panel_glass: Option<String>,
    pub panel_ground: Option<i64>,
    pub panel_darken: Option<i64>,
    pub panel_bend: Option<i64>,
    pub panel_rim: Option<bool>,
    pub panel_edge: Option<i64>,
}

impl Default for WindowsSetting {
    fn default() -> WindowsSetting {
        WindowsSetting {
            press: true,
            throw: true,
            throw_carry: None,
            focus_follows_pointer: true,
            spacing: None,
            layout: None,
            tiling_new_window: None,
            scrolling_focus: None,
            floating_snap: None,
            glass: None,
            glass_focused: None,
            glass_others: None,
            glass_blur: None,
            glass_darken: None,
            glass_bend: None,
            glass_rim: None,
            solid_apps: None,
            panel_glass: None,
            panel_ground: None,
            panel_darken: None,
            panel_bend: None,
            panel_rim: None,
            panel_edge: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::modules) struct FilesSetting {
    pub file_manager: bool,
}

impl Default for FilesSetting {
    fn default() -> Self {
        FilesSetting { file_manager: true }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::modules) struct TerminalSetting {
    pub prompt: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::modules) struct PointerSetting {
    pub theme: Option<String>,
    pub colour: Option<String>,
    pub fill: Option<String>,
    pub outline: Option<String>,
    pub size: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::modules) struct BarSetting {
    pub background: Option<String>,
    pub shape: Option<String>,
    pub solid: Option<bool>,
    pub numbering: Option<String>,
    pub zero_icon: Option<String>,
    pub workspaces: Option<String>,
    pub logo: Option<String>,
    pub start: Vec<String>,
    pub end: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::modules) struct ClockSetting {
    pub hours24: bool,
}

impl Default for ClockSetting {
    fn default() -> ClockSetting {
        ClockSetting { hours24: true }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::modules) struct IdleSetting {
    pub dim: Option<i64>,
    pub lock: Option<i64>,
    pub screen_off: Option<i64>,
    pub sleep: Option<i64>,
    pub lid: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::modules) struct BatterySetting {
    pub warn_at: Option<i64>,
    pub saver_below: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::modules) struct NightlightSetting {
    pub schedule: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub warmth: Option<i64>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::modules) struct FingerprintSetting {
    pub unlock: bool,
    pub names: BTreeMap<String, String>,
}

impl Default for FingerprintSetting {
    fn default() -> FingerprintSetting {
        FingerprintSetting {
            unlock: true,
            names: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::modules) struct CornersSetting {
    pub sizes: BTreeMap<String, i64>,
    pub level: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::modules) struct Settings {
    pub theme: ThemeChoice,
    pub wallpaper: WallpaperSetting,
    pub sounds: SoundsSetting,
    pub browser: BrowserSetting,
    pub game_mode: GameModeSetting,
    pub fonts: FontsSetting,
    pub camera: CameraSetting,
    pub windows: WindowsSetting,
    pub files: FilesSetting,
    pub terminal: TerminalSetting,
    pub corners: CornersSetting,
    pub pointer: PointerSetting,
    pub bar: BarSetting,
    pub clock: ClockSetting,
    pub idle: IdleSetting,
    pub battery: BatterySetting,
    pub nightlight: NightlightSetting,
    pub fingerprint: FingerprintSetting,
}
