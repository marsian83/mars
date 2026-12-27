use std::collections::BTreeMap;
use std::io;
use std::ops::RangeInclusive;
use std::path::PathBuf;

use thiserror::Error;
use toml_edit::TomlError;

use super::flash_colour::FlashColour;
use super::game_mode::GameModeSetting;
use super::notifications::{LockedNotes, NotificationsSetting};
use super::text_size::TextSize;

#[derive(Debug, Error)]
pub enum SettingsError {
    #[error("{}: {source}", path.display())]
    Io { path: PathBuf, source: io::Error },
    #[error("{} isn't TOML: {source}", path.display())]
    Broken { path: PathBuf, source: TomlError },
    #[error("{}: {name} isn't a table", path.display())]
    NotATable { path: PathBuf, name: String },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThemeChoice {
    pub scheme: Option<String>,
    pub accent: Option<String>,
}

pub const DEFAULT_STRENGTH: f64 = 0.85;
pub const EFFECT_PERCENTS: RangeInclusive<i64> = 0..=100;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WallpaperEffects {
    pub darken: i64,
    pub blur: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct YourPicture {
    pub path: PathBuf,
    pub name: String,
    pub strength: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WallpaperSetting {
    pub file: Option<PathBuf>,
    pub original: Option<PathBuf>,
    pub origin: Option<String>,
    pub name: Option<String>,
    pub made_for: Option<String>,
    pub strength: f64,
    pub favourites: BTreeMap<String, Vec<String>>,
    pub follow: bool,
    pub effects: WallpaperEffects,
    pub yours: Vec<YourPicture>,
    pub yours_unreadable: bool,
}

impl Default for WallpaperSetting {
    fn default() -> WallpaperSetting {
        WallpaperSetting {
            file: None,
            original: None,
            origin: None,
            name: None,
            made_for: None,
            strength: DEFAULT_STRENGTH,
            favourites: BTreeMap::new(),
            follow: true,
            effects: WallpaperEffects::default(),
            yours: Vec::new(),
            yours_unreadable: false,
        }
    }
}

pub(super) const DEFAULT_NOTIFICATIONS_VOLUME: f64 = 0.7;
pub(super) const DEFAULT_SYSTEM_VOLUME: f64 = 0.3;

#[derive(Clone, Debug, PartialEq)]
pub struct SoundsSetting {
    pub theme: Option<String>,
    pub notifications_volume: f64,
    pub system_volume: f64,
    pub picks: BTreeMap<String, String>,
}

impl Default for SoundsSetting {
    fn default() -> SoundsSetting {
        SoundsSetting {
            theme: None,
            notifications_volume: DEFAULT_NOTIFICATIONS_VOLUME,
            system_volume: DEFAULT_SYSTEM_VOLUME,
            picks: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IconColor {
    #[default]
    Original,
    Tinted,
}

impl IconColor {
    #[must_use]
    pub fn from_name(name: &str) -> Option<IconColor> {
        match name {
            "original" => Some(IconColor::Original),
            "tinted" => Some(IconColor::Tinted),
            _ => None,
        }
    }

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            IconColor::Original => "original",
            IconColor::Tinted => "tinted",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TopButton {
    #[default]
    BottomRight,
    BottomCenter,
    TopCenter,
    Nowhere,
}

impl TopButton {
    #[must_use]
    pub fn from_name(name: &str) -> Option<TopButton> {
        match name {
            "bottom_right" => Some(TopButton::BottomRight),
            "bottom_center" => Some(TopButton::BottomCenter),
            "top_center" => Some(TopButton::TopCenter),
            "none" => Some(TopButton::Nowhere),
            _ => None,
        }
    }

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            TopButton::BottomRight => "bottom_right",
            TopButton::BottomCenter => "bottom_center",
            TopButton::TopCenter => "top_center",
            TopButton::Nowhere => "none",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppsSetting {
    pub follow_theme: bool,
    pub icon_color: IconColor,
}

impl Default for AppsSetting {
    fn default() -> AppsSetting {
        AppsSetting {
            follow_theme: true,
            icon_color: IconColor::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserSetting {
    pub follow_theme: bool,
    pub translucent: bool,
    pub sites: bool,
    pub site: BTreeMap<String, bool>,
    pub feature: BTreeMap<String, bool>,
    pub scroll_to_top: TopButton,
}

impl Default for BrowserSetting {
    fn default() -> BrowserSetting {
        BrowserSetting {
            follow_theme: true,
            translucent: true,
            sites: true,
            site: BTreeMap::new(),
            feature: BTreeMap::new(),
            scroll_to_top: TopButton::default(),
        }
    }
}

impl BrowserSetting {
    #[must_use]
    pub fn site_on(&self, id: &str) -> bool {
        self.site.get(id).copied().unwrap_or(true)
    }

    #[must_use]
    pub fn feature_on(&self, id: &str) -> bool {
        self.feature.get(id).copied().unwrap_or(true)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontChoice {
    pub id: String,
    pub family: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FontsSetting {
    pub text: Option<FontChoice>,
    pub code: Option<FontChoice>,
    pub size: TextSize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CameraChoice {
    pub preset: Option<String>,
    pub fps: Option<i64>,
    pub values: BTreeMap<String, i64>,
    pub flags: BTreeMap<String, bool>,
}

impl CameraChoice {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == CameraChoice::default()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CameraSetting {
    pub flat: CameraChoice,
    pub cameras: BTreeMap<String, CameraChoice>,
    pub selected: Option<String>,
    pub presets: BTreeMap<String, BTreeMap<String, i64>>,
    pub order: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowsSetting {
    pub press: bool,
    pub throw: bool,
    pub throw_carry: Option<String>,
    pub focus_follows_pointer: bool,
    pub spacing: Option<String>,
    pub layout: Option<String>,
    pub tiling_new_window: Option<String>,
    pub scrolling_focus: Option<String>,
    pub switcher: Option<String>,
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
            switcher: None,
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
pub struct FilesSetting {
    pub file_manager: bool,
}

impl Default for FilesSetting {
    fn default() -> Self {
        FilesSetting { file_manager: true }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TerminalSetting {
    pub prompt: Option<String>,
    pub prompt_fish: Option<String>,
    pub prompt_bash: Option<String>,
    pub text_size: Option<String>,
    pub cursor: Option<String>,
    pub cursor_blink: Option<bool>,
    pub suggest: Option<bool>,
    pub colour: Option<bool>,
    pub copy_on_select: Option<bool>,
    pub right_click: Option<String>,
    pub notify: Option<bool>,
    pub notify_after: Option<i64>,
    pub ask_before_closing: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PointerSetting {
    pub theme: Option<String>,
    pub colour: Option<String>,
    pub fill: Option<String>,
    pub outline: Option<String>,
    pub size: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BarSetting {
    pub background: Option<String>,
    pub shape: Option<String>,
    pub solid: Option<bool>,
    pub shortcuts: Option<bool>,
    pub numbering: Option<String>,
    pub zero_icon: Option<String>,
    pub workspaces: Option<String>,
    pub logo: Option<String>,
    pub start: Vec<String>,
    pub end: Vec<String>,
    pub off: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClockSetting {
    pub hours24: bool,
    pub week_start: Option<String>,
    pub city: Option<String>,
}

impl Default for ClockSetting {
    fn default() -> ClockSetting {
        ClockSetting {
            hours24: true,
            week_start: None,
            city: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IdleSetting {
    pub both: IdleTimes,
    pub on_battery: IdleTimes,
    pub on_charger: IdleTimes,
    pub lid: Option<String>,
    pub battery_lid: Option<String>,
    pub charger_lid: Option<String>,
    pub power_button: Option<String>,
    pub once_locked: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LockScreenSetting {
    pub message: Option<String>,
    pub music: Option<bool>,
    pub notifications: LockedNotes,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IdleTimes {
    pub dim: Option<i64>,
    pub lock: Option<i64>,
    pub screen_off: Option<i64>,
    pub sleep: Option<i64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BatterySetting {
    pub warn_at: Option<i64>,
    pub saver_below: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NightlightSetting {
    pub schedule: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub warmth: Option<i64>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FingerprintSetting {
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
pub struct CornersSetting {
    pub sizes: BTreeMap<String, i64>,
    pub level: Option<String>,
    pub websites: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct InputSetting {
    pub num_lock: bool,
    pub number_pad: bool,
    pub swap_alt_super: Option<String>,
    pub touchpad_sensitivity: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each switch of the Accessibility page is on or off on its own"
)]
pub struct AccessibilitySetting {
    pub reduce_motion: bool,
    pub reduce_transparency: bool,
    pub zoom_keys: bool,
    pub same_sound: bool,
    pub flash: bool,
    pub flash_colour: FlashColour,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    pub theme: ThemeChoice,
    pub wallpaper: WallpaperSetting,
    pub sounds: SoundsSetting,
    pub apps: AppsSetting,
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
    pub lock_screen: LockScreenSetting,
    pub notifications: NotificationsSetting,
    pub battery: BatterySetting,
    pub nightlight: NightlightSetting,
    pub fingerprint: FingerprintSetting,
    pub input: InputSetting,
    pub accessibility: AccessibilitySetting,
}
