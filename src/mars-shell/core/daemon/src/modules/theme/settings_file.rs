use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};

use rustix::fs::{FlockOperation, Mode, OFlags};
use thiserror::Error;
use toml_edit::{DocumentMut, Item, Table, TomlError};

use crate::modules::fonts::text_size::TextSize;
use crate::util::xdg;

const FILE_NAME: &str = "settings.toml";
const THEME: &str = "theme";
const WALLPAPER: &str = "wallpaper";
const FAVOURITES: &str = "favourites";
pub(in crate::modules) const SOUNDS: &str = "sounds";
pub(in crate::modules) const SOUND_PICKS: &str = "sounds.pick";
pub(in crate::modules) const NOTIFICATIONS_VOLUME: &str = "volume";
pub(in crate::modules) const SYSTEM_VOLUME: &str = "system_volume";
const PICK: &str = "pick";
pub(in crate::modules) const BROWSER: &str = "browser";
pub(in crate::modules) const FOLLOW_THEME: &str = "follow_theme";
pub(in crate::modules) const TRANSLUCENT: &str = "translucent";
pub(in crate::modules) const SITES: &str = "sites";
pub(in crate::modules) const BROWSER_SITES: &str = "browser.site";
const SITE: &str = "site";
pub(in crate::modules) const GAME_MODE: &str = "game_mode";
pub(in crate::modules) const HOLD_NOTIFICATIONS: &str = "hold_notifications";
pub(in crate::modules) const MUTE_CLICKS: &str = "mute_clicks";
pub(in crate::modules) const KEEP_AWAKE: &str = "keep_awake";
pub(in crate::modules) const PERFORMANCE_ON_BATTERY: &str = "performance_on_battery";
pub(in crate::modules) const UPSCALE: &str = "upscale";
pub(in crate::modules) const RENDER_SCALE: &str = "render_scale";
pub(in crate::modules) const OVERLAY: &str = "overlay";
pub(in crate::modules) const FONTS: &str = "fonts";
pub(in crate::modules) const FONT_SIZE: &str = "size";
const TEXT_FONT: &str = "text";
const CODE_FONT: &str = "code";
pub(in crate::modules) const TEXT_FONT_TABLE: &str = "fonts.text";
pub(in crate::modules) const CODE_FONT_TABLE: &str = "fonts.code";
pub(in crate::modules) const FONT_ID: &str = "id";
pub(in crate::modules) const FONT_FAMILY: &str = "family";
pub(in crate::modules) const CAMERA: &str = "camera";
pub(in crate::modules) const CAMERA_PRESETS: &str = "camera.presets";
pub(in crate::modules) const CAMERA_PRESET: &str = "preset";
pub(in crate::modules) const CAMERA_FPS: &str = "fps";
pub(in crate::modules) const CAMERA_VALUES: &str = "values";
pub(in crate::modules) const CAMERA_ORDER: &str = "order";
pub(in crate::modules) const CAMERA_MIRROR: &str = "mirror";
pub(in crate::modules) const CAMERA_EFFECTS: &str = "effects";
pub(in crate::modules) const CAMERA_SELECTED: &str = "selected";
pub(in crate::modules) const CAMERA_CAMERAS: &str = "camera.cameras";
const CAMERA_OWN_PRESETS: &str = "presets";
pub(in crate::modules) const CAMERA_EACH: &str = "cameras";
pub(in crate::modules) const WINDOWS: &str = "windows";
pub(in crate::modules) const PRESS: &str = "press";
pub(in crate::modules) const THROW: &str = "throw";
pub(in crate::modules) const THROW_CARRY: &str = "throw_carry";
pub(in crate::modules) const FOCUS_FOLLOWS_POINTER: &str = "focus_follows_pointer";
pub(in crate::modules) const SPACING: &str = "spacing";
pub(in crate::modules) const GLASS: &str = "glass";
pub(in crate::modules) const GLASS_FOCUSED: &str = "glass_focused";
pub(in crate::modules) const GLASS_OTHERS: &str = "glass_others";
pub(in crate::modules) const GLASS_BLUR: &str = "glass_blur";
pub(in crate::modules) const GLASS_DARKEN: &str = "glass_darken";
pub(in crate::modules) const GLASS_BEND: &str = "glass_bend";
pub(in crate::modules) const GLASS_RIM: &str = "glass_rim";
pub(in crate::modules) const SOLID_APPS: &str = "solid_apps";
pub(in crate::modules) const PANEL_GLASS: &str = "panel_glass";
pub(in crate::modules) const PANEL_GROUND: &str = "panel_ground";
pub(in crate::modules) const PANEL_DARKEN: &str = "panel_darken";
pub(in crate::modules) const PANEL_BEND: &str = "panel_bend";
pub(in crate::modules) const PANEL_RIM: &str = "panel_rim";
pub(in crate::modules) const PANEL_EDGE: &str = "panel_edge";
const FILES: &str = "files";
const FILE_MANAGER: &str = "file_manager";
pub(in crate::modules) const TERMINAL: &str = "terminal";
pub(in crate::modules) const PROMPT: &str = "prompt";
pub(in crate::modules) const CORNERS: &str = "corners";
pub(in crate::modules) const BAR: &str = "bar";
pub(in crate::modules) const BAR_BACKGROUND: &str = "background";
pub(in crate::modules) const BAR_SHAPE: &str = "shape";
pub(in crate::modules) const BAR_SOLID: &str = "solid";
pub(in crate::modules) const BAR_NUMBERING: &str = "numbering";
pub(in crate::modules) const BAR_ZERO_ICON: &str = "zero_icon";
pub(in crate::modules) const BAR_WORKSPACES: &str = "workspaces";
pub(in crate::modules) const BAR_LOGO: &str = "logo";
pub(in crate::modules) const BAR_START: &str = "start";
pub(in crate::modules) const BAR_END: &str = "end";
pub(in crate::modules) const POINTER: &str = "pointer";
pub(in crate::modules) const POINTER_THEME: &str = "theme";
pub(in crate::modules) const POINTER_COLOUR: &str = "colour";
pub(in crate::modules) const POINTER_FILL: &str = "fill";
pub(in crate::modules) const POINTER_OUTLINE: &str = "outline";
pub(in crate::modules) const POINTER_SIZE: &str = "size";
pub(in crate::modules) const CLOCK: &str = "clock";
pub(in crate::modules) const CLOCK_HOURS24: &str = "hours24";
pub(in crate::modules) const IDLE: &str = "idle";
pub(in crate::modules) const IDLE_DIM: &str = "dim";
pub(in crate::modules) const IDLE_LOCK: &str = "lock";
pub(in crate::modules) const IDLE_SCREEN_OFF: &str = "screen_off";
pub(in crate::modules) const IDLE_SLEEP: &str = "sleep";
pub(in crate::modules) const IDLE_LID: &str = "lid";
pub(in crate::modules) const BATTERY: &str = "battery";
pub(in crate::modules) const BATTERY_WARN_AT: &str = "warn_at";
pub(in crate::modules) const BATTERY_SAVER_BELOW: &str = "saver_below";
pub(in crate::modules) const NIGHTLIGHT: &str = "nightlight";
pub(in crate::modules) const NIGHTLIGHT_SCHEDULE: &str = "schedule";
pub(in crate::modules) const NIGHTLIGHT_FROM: &str = "from";
pub(in crate::modules) const NIGHTLIGHT_TO: &str = "to";
pub(in crate::modules) const NIGHTLIGHT_WARMTH: &str = "warmth";
pub(in crate::modules) const NIGHTLIGHT_LATITUDE: &str = "latitude";
pub(in crate::modules) const NIGHTLIGHT_LONGITUDE: &str = "longitude";
pub(in crate::modules) const FINGERPRINT: &str = "fingerprint";
pub(in crate::modules) const FINGERPRINT_UNLOCK: &str = "unlock";
pub(in crate::modules) const FINGERPRINT_NAMES: &str = "names";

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

const DEFAULT_SOUND_VOLUME: f64 = 0.7;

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

const DEFAULT_RENDER_SCALE: f64 = 0.67;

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
    pub mirror: Option<bool>,
    pub effects: Option<bool>,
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
    pub corners: BTreeMap<String, i64>,
    pub pointer: PointerSetting,
    pub bar: BarSetting,
    pub clock: ClockSetting,
    pub idle: IdleSetting,
    pub battery: BatterySetting,
    pub nightlight: NightlightSetting,
    pub fingerprint: FingerprintSetting,
}

#[must_use]
pub(in crate::modules) fn settings_path() -> PathBuf {
    xdg::config().join("mars").join(FILE_NAME)
}

fn io_error(path: &Path) -> impl FnOnce(io::Error) -> SettingsError + '_ {
    move |source| SettingsError::Io {
        path: path.to_path_buf(),
        source,
    }
}

fn document(path: &Path) -> Result<DocumentMut, SettingsError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(io_error(path)(error)),
    };
    text.parse().map_err(|source| SettingsError::Broken {
        path: path.to_path_buf(),
        source,
    })
}

fn text_in(table: Option<&Table>, key: &str) -> Option<String> {
    table?.get(key)?.as_str().map(String::from)
}

fn texts_in(table: Option<&Table>, key: &str) -> Vec<String> {
    table
        .and_then(|table| table.get(key))
        .and_then(Item::as_array)
        .map(|texts| {
            texts
                .iter()
                .filter_map(|text| text.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

fn favourites_in(wallpaper: Option<&Table>) -> BTreeMap<String, Vec<String>> {
    let Some(favourites) = wallpaper
        .and_then(|table| table.get(FAVOURITES))
        .and_then(Item::as_table)
    else {
        return BTreeMap::new();
    };
    favourites
        .iter()
        .filter_map(|(scheme, urls)| {
            let urls: Vec<String> = urls
                .as_array()?
                .iter()
                .filter_map(|url| url.as_str().map(String::from))
                .collect();
            Some((scheme.to_string(), urls))
        })
        .collect()
}

fn picks_in(sounds: Option<&Table>) -> BTreeMap<String, String> {
    let Some(picks) = sounds
        .and_then(|table| table.get(PICK))
        .and_then(Item::as_table)
    else {
        return BTreeMap::new();
    };
    picks
        .iter()
        .filter_map(|(event, pick)| Some((event.to_string(), pick.as_str()?.to_string())))
        .collect()
}

fn flags_under(table: Option<&Table>, key: &str) -> BTreeMap<String, bool> {
    let Some(flags) = table
        .and_then(|table| table.get(key))
        .and_then(Item::as_table)
    else {
        return BTreeMap::new();
    };
    flags
        .iter()
        .filter_map(|(name, flag)| Some((name.to_string(), flag.as_bool()?)))
        .collect()
}

fn number_in(table: Option<&Table>, key: &str) -> Option<f64> {
    let value = table?.get(key)?;
    value
        .as_float()
        .or_else(|| value.as_integer().map(|whole| whole as f64))
}

fn integer_in(table: Option<&Table>, key: &str) -> Option<i64> {
    table?.get(key)?.as_integer()
}

fn flag_in(table: Option<&Table>, key: &str) -> Option<bool> {
    table?.get(key)?.as_bool()
}

pub(in crate::modules) fn read_settings(path: &Path) -> Result<Settings, SettingsError> {
    Ok(settings_in(&document(path)?))
}

fn settings_in(document: &DocumentMut) -> Settings {
    let theme = document.get(THEME).and_then(Item::as_table);
    let wallpaper = document.get(WALLPAPER).and_then(Item::as_table);
    let sounds = document.get(SOUNDS).and_then(Item::as_table);
    let browser = document.get(BROWSER).and_then(Item::as_table);
    let game_mode = document.get(GAME_MODE).and_then(Item::as_table);
    let defaults = WallpaperSetting::default();
    let browser_defaults = BrowserSetting::default();
    let notifications_volume =
        number_in(sounds, NOTIFICATIONS_VOLUME).unwrap_or(DEFAULT_SOUND_VOLUME);
    Settings {
        theme: ThemeChoice {
            scheme: text_in(theme, "scheme"),
            accent: text_in(theme, "accent"),
        },
        wallpaper: WallpaperSetting {
            file: text_in(wallpaper, "file").map(PathBuf::from),
            original: text_in(wallpaper, "original").map(PathBuf::from),
            origin: text_in(wallpaper, "origin"),
            made_for: text_in(wallpaper, "made_for"),
            strength: number_in(wallpaper, "strength").unwrap_or(defaults.strength),
            favourites: favourites_in(wallpaper),
            follow: flag_in(wallpaper, "follow").unwrap_or(defaults.follow),
        },
        sounds: SoundsSetting {
            theme: text_in(sounds, "theme"),
            notifications_volume,
            system_volume: number_in(sounds, SYSTEM_VOLUME).unwrap_or(notifications_volume),
            picks: picks_in(sounds),
        },
        browser: BrowserSetting {
            follow_theme: flag_in(browser, FOLLOW_THEME).unwrap_or(browser_defaults.follow_theme),
            translucent: flag_in(browser, TRANSLUCENT).unwrap_or(browser_defaults.translucent),
            sites: flag_in(browser, SITES).unwrap_or(browser_defaults.sites),
            site: flags_under(browser, SITE),
        },
        game_mode: game_mode_in(game_mode),
        fonts: fonts_in(document.get(FONTS).and_then(Item::as_table)),
        camera: camera_in(document.get(CAMERA).and_then(Item::as_table)),
        windows: windows_in(document.get(WINDOWS).and_then(Item::as_table)),
        files: FilesSetting {
            file_manager: flag_in(document.get(FILES).and_then(Item::as_table), FILE_MANAGER)
                .unwrap_or(FilesSetting::default().file_manager),
        },
        terminal: TerminalSetting {
            prompt: text_in(document.get(TERMINAL).and_then(Item::as_table), PROMPT),
        },
        corners: integers_in(document.get(CORNERS).and_then(Item::as_table)),
        pointer: pointer_in(document.get(POINTER).and_then(Item::as_table)),
        bar: bar_in(document.get(BAR).and_then(Item::as_table)),
        clock: ClockSetting {
            hours24: flag_in(document.get(CLOCK).and_then(Item::as_table), CLOCK_HOURS24)
                .unwrap_or(ClockSetting::default().hours24),
        },
        idle: idle_in(document.get(IDLE).and_then(Item::as_table)),
        battery: battery_in(document.get(BATTERY).and_then(Item::as_table)),
        nightlight: nightlight_in(document.get(NIGHTLIGHT).and_then(Item::as_table)),
        fingerprint: fingerprint_in(document.get(FINGERPRINT).and_then(Item::as_table)),
    }
}

fn fingerprint_in(table: Option<&Table>) -> FingerprintSetting {
    let names = table
        .and_then(|table| table.get(FINGERPRINT_NAMES))
        .and_then(Item::as_table)
        .map(|names| {
            names
                .iter()
                .filter_map(|(slot, name)| Some((slot.to_string(), name.as_str()?.to_string())))
                .collect()
        })
        .unwrap_or_default();
    FingerprintSetting {
        unlock: flag_in(table, FINGERPRINT_UNLOCK).unwrap_or(FingerprintSetting::default().unlock),
        names,
    }
}

fn nightlight_in(table: Option<&Table>) -> NightlightSetting {
    NightlightSetting {
        schedule: text_in(table, NIGHTLIGHT_SCHEDULE),
        from: text_in(table, NIGHTLIGHT_FROM),
        to: text_in(table, NIGHTLIGHT_TO),
        warmth: integer_in(table, NIGHTLIGHT_WARMTH),
        latitude: number_in(table, NIGHTLIGHT_LATITUDE),
        longitude: number_in(table, NIGHTLIGHT_LONGITUDE),
    }
}

fn idle_in(table: Option<&Table>) -> IdleSetting {
    IdleSetting {
        dim: integer_in(table, IDLE_DIM),
        lock: integer_in(table, IDLE_LOCK),
        screen_off: integer_in(table, IDLE_SCREEN_OFF),
        sleep: integer_in(table, IDLE_SLEEP),
        lid: text_in(table, IDLE_LID),
    }
}

fn battery_in(table: Option<&Table>) -> BatterySetting {
    BatterySetting {
        warn_at: integer_in(table, BATTERY_WARN_AT),
        saver_below: integer_in(table, BATTERY_SAVER_BELOW),
    }
}

fn bar_in(table: Option<&Table>) -> BarSetting {
    BarSetting {
        background: text_in(table, BAR_BACKGROUND),
        shape: text_in(table, BAR_SHAPE),
        solid: flag_in(table, BAR_SOLID),
        numbering: text_in(table, BAR_NUMBERING),
        zero_icon: text_in(table, BAR_ZERO_ICON),
        workspaces: text_in(table, BAR_WORKSPACES),
        logo: text_in(table, BAR_LOGO),
        start: texts_in(table, BAR_START),
        end: texts_in(table, BAR_END),
    }
}

fn pointer_in(table: Option<&Table>) -> PointerSetting {
    PointerSetting {
        theme: text_in(table, POINTER_THEME),
        colour: text_in(table, POINTER_COLOUR),
        fill: text_in(table, POINTER_FILL),
        outline: text_in(table, POINTER_OUTLINE),
        size: table
            .and_then(|table| table.get(POINTER_SIZE))
            .and_then(Item::as_integer),
    }
}

fn integers_in(table: Option<&Table>) -> BTreeMap<String, i64> {
    let Some(table) = table else {
        return BTreeMap::new();
    };
    table
        .iter()
        .filter_map(|(key, item)| Some((key.to_string(), item.as_integer()?)))
        .collect()
}

fn camera_choice_in(table: Option<&Table>) -> CameraChoice {
    CameraChoice {
        preset: text_in(table, CAMERA_PRESET),
        fps: integer_in(table, CAMERA_FPS),
        values: integers_in(table.and_then(|table| table.get(CAMERA_VALUES)?.as_table())),
        mirror: flag_in(table, CAMERA_MIRROR),
        effects: flag_in(table, CAMERA_EFFECTS),
    }
}

fn camera_in(camera: Option<&Table>) -> CameraSetting {
    let subtable = |key: &str| camera?.get(key)?.as_table();
    let presets = subtable(CAMERA_OWN_PRESETS).map_or_else(BTreeMap::new, |presets| {
        presets
            .iter()
            .filter_map(|(name, preset)| {
                Some((name.to_string(), integers_in(Some(preset.as_table()?))))
            })
            .collect()
    });
    let cameras = subtable(CAMERA_EACH).map_or_else(BTreeMap::new, |cameras| {
        cameras
            .iter()
            .filter_map(|(key, choice)| {
                Some((key.to_string(), camera_choice_in(Some(choice.as_table()?))))
            })
            .collect()
    });
    CameraSetting {
        flat: camera_choice_in(camera),
        cameras,
        selected: text_in(camera, CAMERA_SELECTED),
        presets,
        order: texts_in(camera, CAMERA_ORDER),
    }
}

fn fonts_in(fonts: Option<&Table>) -> FontsSetting {
    let choice = |kind: &str| {
        let table = fonts?.get(kind)?.as_table();
        Some(FontChoice {
            id: text_in(table, FONT_ID)?,
            family: text_in(table, FONT_FAMILY)?,
        })
    };
    FontsSetting {
        text: choice(TEXT_FONT),
        code: choice(CODE_FONT),
        size: number_in(fonts, FONT_SIZE)
            .and_then(TextSize::from_factor)
            .unwrap_or_default(),
    }
}

fn windows_in(table: Option<&Table>) -> WindowsSetting {
    let defaults = WindowsSetting::default();
    WindowsSetting {
        press: flag_in(table, PRESS).unwrap_or(defaults.press),
        throw: flag_in(table, THROW).unwrap_or(defaults.throw),
        throw_carry: text_in(table, THROW_CARRY),
        focus_follows_pointer: flag_in(table, FOCUS_FOLLOWS_POINTER)
            .unwrap_or(defaults.focus_follows_pointer),
        spacing: text_in(table, SPACING),
        glass: text_in(table, GLASS),
        glass_focused: integer_in(table, GLASS_FOCUSED),
        glass_others: integer_in(table, GLASS_OTHERS),
        glass_blur: integer_in(table, GLASS_BLUR),
        glass_darken: integer_in(table, GLASS_DARKEN),
        glass_bend: integer_in(table, GLASS_BEND),
        glass_rim: flag_in(table, GLASS_RIM),
        solid_apps: text_in(table, SOLID_APPS),
        panel_glass: text_in(table, PANEL_GLASS),
        panel_ground: integer_in(table, PANEL_GROUND),
        panel_darken: integer_in(table, PANEL_DARKEN),
        panel_bend: integer_in(table, PANEL_BEND),
        panel_rim: flag_in(table, PANEL_RIM),
        panel_edge: integer_in(table, PANEL_EDGE),
    }
}

fn game_mode_in(table: Option<&Table>) -> GameModeSetting {
    let defaults = GameModeSetting::default();
    let flag = |key: &str, default: bool| flag_in(table, key).unwrap_or(default);
    GameModeSetting {
        hold_notifications: flag(HOLD_NOTIFICATIONS, defaults.hold_notifications),
        mute_clicks: flag(MUTE_CLICKS, defaults.mute_clicks),
        keep_awake: flag(KEEP_AWAKE, defaults.keep_awake),
        performance_on_battery: flag(PERFORMANCE_ON_BATTERY, defaults.performance_on_battery),
        upscale: flag(UPSCALE, defaults.upscale),
        render_scale: number_in(table, RENDER_SCALE).unwrap_or(defaults.render_scale),
        overlay: flag(OVERLAY, defaults.overlay),
    }
}

#[must_use]
pub(in crate::modules) fn settings_or_default(path: &Path) -> Settings {
    read_settings(path).unwrap_or_else(|error| {
        log::warn!("{error}");
        Settings::default()
    })
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::modules) enum Entry {
    Text(String),
    Flag(bool),
    Number(f64),
    Texts(Vec<String>),
    Integer(i64),
    Integers(Vec<(String, i64)>),
    TextTable(Vec<(String, String)>),
    Table(Vec<(String, Entry)>),
    Absent,
}

fn entry_item(entry: &Entry) -> Option<Item> {
    Some(match entry {
        Entry::Text(text) => toml_edit::value(text.as_str()),
        Entry::Flag(flag) => toml_edit::value(*flag),
        Entry::Number(number) => toml_edit::value(*number),
        Entry::Texts(texts) => {
            let list: toml_edit::Array = texts.iter().map(String::as_str).collect();
            toml_edit::value(list)
        }
        Entry::Integer(integer) => toml_edit::value(*integer),
        Entry::Integers(integers) => {
            let mut numbers = Table::new();
            for (name, integer) in integers {
                numbers.insert(name, toml_edit::value(*integer));
            }
            Item::Table(numbers)
        }
        Entry::TextTable(texts) => {
            let mut named = Table::new();
            for (name, text) in texts {
                named.insert(name, toml_edit::value(text.as_str()));
            }
            Item::Table(named)
        }
        Entry::Table(entries) => {
            let mut nested = Table::new();
            for (name, entry) in entries {
                if let Some(item) = entry_item(entry) {
                    nested.insert(name, item);
                }
            }
            Item::Table(nested)
        }
        Entry::Absent => return None,
    })
}

pub(in crate::modules) fn update_table(
    path: &Path,
    table_name: &str,
    entries: &[(&str, Entry)],
) -> Result<Settings, SettingsError> {
    update_table_if(path, table_name, entries, |_| true).map(|updated| match updated {
        Update::Written(settings) | Update::Unchanged(settings) => settings,
    })
}

pub(in crate::modules) enum Update {
    Written(Settings),
    Unchanged(Settings),
}

pub(in crate::modules) fn update_table_if(
    path: &Path,
    table_name: &str,
    entries: &[(&str, Entry)],
    still_wanted: impl FnOnce(&Settings) -> bool,
) -> Result<Update, SettingsError> {
    let edit = Edit {
        path,
        when_missing: WhenMissing::StartEmpty,
        table_name,
        entries,
    };
    edited(&edit, still_wanted)
}

#[derive(Clone, Copy)]
pub(in crate::modules) enum WhenMissing<'seed> {
    StartEmpty,
    StartFrom(&'seed Path),
    Leave,
}

pub(in crate::modules) struct Edit<'edit> {
    pub path: &'edit Path,
    pub when_missing: WhenMissing<'edit>,
    pub table_name: &'edit str,
    pub entries: &'edit [(&'edit str, Entry)],
}

pub(super) fn locked_folder(path: &Path) -> Result<OwnedFd, SettingsError> {
    let folder = path.parent().expect("a settings file is in a folder");
    fs::create_dir_all(folder).map_err(io_error(folder))?;
    let folder_lock = rustix::fs::open(
        folder,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|errno| io_error(folder)(errno.into()))?;
    rustix::fs::flock(&folder_lock, FlockOperation::LockExclusive)
        .map_err(|errno| io_error(folder)(errno.into()))?;
    Ok(folder_lock)
}

pub(in crate::modules) fn edited(
    edit: &Edit<'_>,
    still_wanted: impl FnOnce(&Settings) -> bool,
) -> Result<Update, SettingsError> {
    let Edit {
        path,
        when_missing,
        table_name,
        entries,
    } = *edit;
    let folder_lock = locked_folder(path)?;
    let mut document = match (path.exists(), when_missing) {
        (true, _) | (false, WhenMissing::StartEmpty) => document(path)?,
        (false, WhenMissing::StartFrom(seed)) => document(seed)?,
        (false, WhenMissing::Leave) => return Ok(Update::Unchanged(Settings::default())),
    };
    let before = settings_in(&document);
    if !still_wanted(&before) {
        return Ok(Update::Unchanged(before));
    }
    let not_a_table = || SettingsError::NotATable {
        path: path.to_path_buf(),
        name: table_name.to_string(),
    };
    let mut table = document.as_table_mut();
    for part in table_name.split('.') {
        table = table
            .entry(part)
            .or_insert_with(toml_edit::table)
            .as_table_mut()
            .ok_or_else(not_a_table)?;
    }
    for (key, entry) in entries {
        match entry_item(entry) {
            Some(item) => table.insert(key, item),
            None => table.remove(key),
        };
    }
    replace_atomically(path, &document.to_string())?;
    drop(folder_lock);
    Ok(Update::Written(settings_in(&document)))
}

pub(super) fn copied_tables(to: &Path, from: &Path, names: &[&str]) -> Result<(), SettingsError> {
    let source = document(from)?;
    let folder_lock = locked_folder(to)?;
    let mut document = document(to)?;
    for name in names {
        match source.get(name) {
            Some(table) => {
                document.insert(name, table.clone());
            }
            None => {
                document.remove(name);
            }
        }
    }
    replace_atomically(to, &document.to_string())?;
    drop(folder_lock);
    Ok(())
}

fn replace_atomically(path: &Path, text: &str) -> Result<(), SettingsError> {
    let temporary = path.with_file_name(format!(".{FILE_NAME}.{}.tmp", std::process::id()));
    let written = fs::File::create(&temporary).and_then(|mut file| {
        file.write_all(text.as_bytes())?;
        file.sync_all()
    });
    let renamed = written.and_then(|()| fs::rename(&temporary, path));
    if let Err(error) = renamed {
        if let Err(cleanup) = fs::remove_file(&temporary) {
            log::debug!("{}: {cleanup}", temporary.display());
        }
        return Err(io_error(path)(error));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::env;

    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!("mars-settings-{}-{name}", std::process::id()));
        fs::remove_dir_all(&dir).ok();
        dir.join(FILE_NAME)
    }

    #[test]
    fn writing_one_table_keeps_the_others_and_their_comments() {
        let path = scratch("keep");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            "# mine\n[theme]\nscheme = \"nord\"\n\n[sound]\nlimit = 1.5 # loud\n[wallpaper]\nfollow = false\n",
        )
        .unwrap();
        let settings =
            update_table(&path, THEME, &[("accent", Entry::Text("green".into()))]).unwrap();
        assert_eq!(
            settings.theme,
            ThemeChoice {
                scheme: Some("nord".into()),
                accent: Some("green".into())
            }
        );
        assert!(!settings.wallpaper.follow);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("# mine"), "{text}");
        assert!(text.contains("limit = 1.5 # loud"), "{text}");
        let leftovers = fs::read_dir(path.parent().unwrap()).unwrap().count();
        assert_eq!(leftovers, 1, "no temporary file stays behind");
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_missing_file_is_made_and_defaults_fill_the_rest() {
        let path = scratch("new");
        let settings = update_table(
            &path,
            WALLPAPER,
            &[
                ("file", Entry::Text("/w/1.jpg".into())),
                ("follow", Entry::Flag(false)),
            ],
        )
        .unwrap();
        assert_eq!(settings.wallpaper.file, Some(PathBuf::from("/w/1.jpg")));
        assert!(!settings.wallpaper.follow);
        assert_eq!(settings.theme, ThemeChoice::default());
        let cleared = update_table(&path, WALLPAPER, &[("follow", Entry::Absent)]).unwrap();
        assert!(cleared.wallpaper.follow);
        assert!(!fs::read_to_string(&path).unwrap().contains("follow"));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_sounds_table_and_its_picks_round_trip_beside_the_others() {
        let path = scratch("sounds");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            "[theme]\nscheme = \"nord\" # mine\n[wallpaper]\nfollow = false\n",
        )
        .unwrap();
        assert_eq!(
            read_settings(&path).unwrap().sounds,
            SoundsSetting::default()
        );
        update_table(
            &path,
            SOUNDS,
            &[
                ("theme", Entry::Text("ocean".into())),
                (NOTIFICATIONS_VOLUME, Entry::Number(0.4)),
            ],
        )
        .unwrap();
        let before_system_volume = read_settings(&path).unwrap().sounds;
        assert!(
            (before_system_volume.system_volume - 0.4).abs() < f64::EPSILON,
            "a file from before the system volume starts it from the one volume it had"
        );
        update_table(&path, SOUNDS, &[(SYSTEM_VOLUME, Entry::Number(0.25))]).unwrap();
        let settings = update_table(
            &path,
            SOUND_PICKS,
            &[
                ("message", Entry::Text("yaru".into())),
                ("x-mars-key", Entry::Text("none".into())),
            ],
        )
        .unwrap();
        assert_eq!(settings.sounds.theme.as_deref(), Some("ocean"));
        assert!((settings.sounds.notifications_volume - 0.4).abs() < f64::EPSILON);
        assert!((settings.sounds.system_volume - 0.25).abs() < f64::EPSILON);
        let picks: Vec<(&str, &str)> = settings
            .sounds
            .picks
            .iter()
            .map(|(event, pick)| (event.as_str(), pick.as_str()))
            .collect();
        assert_eq!(picks, [("message", "yaru"), ("x-mars-key", "none")]);
        let cleared = update_table(&path, SOUND_PICKS, &[("message", Entry::Absent)]).unwrap();
        assert_eq!(cleared.sounds.picks.len(), 1);
        assert_eq!(cleared.theme.scheme.as_deref(), Some("nord"));
        assert!(!cleared.wallpaper.follow);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("scheme = \"nord\" # mine"), "{text}");
        assert!(text.contains("[sounds.pick]"), "{text}");
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_browser_table_defaults_on_and_round_trips_beside_the_others() {
        let path = scratch("browser");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "[theme]\nscheme = \"nord\" # mine\n").unwrap();
        let defaults = read_settings(&path).unwrap().browser;
        assert_eq!(defaults, BrowserSetting::default());
        assert!(defaults.follow_theme && defaults.translucent && defaults.sites);
        assert!(defaults.site_on("youtube"));
        let settings = update_table(&path, BROWSER, &[(TRANSLUCENT, Entry::Flag(false))]).unwrap();
        assert!(settings.browser.follow_theme && !settings.browser.translucent);
        let settings = update_table(&path, BROWSER, &[(FOLLOW_THEME, Entry::Flag(false))]).unwrap();
        assert!(!settings.browser.follow_theme && !settings.browser.translucent);
        let settings = update_table(&path, BROWSER, &[(SITES, Entry::Flag(false))]).unwrap();
        assert!(!settings.browser.sites);
        let settings =
            update_table(&path, BROWSER_SITES, &[("youtube", Entry::Flag(false))]).unwrap();
        assert!(!settings.browser.site_on("youtube"));
        assert!(settings.browser.site_on("elsewhere"));
        assert!(!settings.browser.sites, "{:?}", settings.browser);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("scheme = \"nord\" # mine"), "{text}");
        assert!(
            text.contains("[browser]\ntranslucent = false\nfollow_theme = false\nsites = false\n"),
            "{text}"
        );
        assert!(text.contains("[browser.site]\nyoutube = false\n"), "{text}");
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_font_tables_round_trip_and_need_both_keys() {
        let path = scratch("fonts");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            "[theme]\nscheme = \"nord\" # mine\n\n[fonts.code]\nid = \"fira-code\"\n",
        )
        .unwrap();
        assert_eq!(read_settings(&path).unwrap().fonts, FontsSetting::default());
        let settings = update_table(
            &path,
            TEXT_FONT_TABLE,
            &[
                (FONT_ID, Entry::Text("file".into())),
                (FONT_FAMILY, Entry::Text("My Font".into())),
            ],
        )
        .unwrap();
        assert_eq!(
            settings.fonts.text,
            Some(FontChoice {
                id: "file".into(),
                family: "My Font".into()
            })
        );
        assert_eq!(settings.fonts.code, None, "a family is needed too");
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("[fonts.text]\nid = \"file\"\nfamily = \"My Font\"\n"),
            "{text}"
        );
        assert!(text.contains("scheme = \"nord\" # mine"), "{text}");
        let cleared = update_table(
            &path,
            TEXT_FONT_TABLE,
            &[(FONT_ID, Entry::Absent), (FONT_FAMILY, Entry::Absent)],
        )
        .unwrap();
        assert_eq!(cleared.fonts, FontsSetting::default());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_text_size_sits_beside_the_font_tables_and_reads_only_as_a_stop() {
        let path = scratch("text-size");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            "[fonts.text]\nid = \"inter\" # mine\nfamily = \"Inter\"\n",
        )
        .unwrap();
        assert_eq!(
            read_settings(&path).unwrap().fonts.size,
            TextSize::default()
        );
        let settings = update_table(&path, FONTS, &[(FONT_SIZE, Entry::Number(1.3))]).unwrap();
        assert_eq!(settings.fonts.size, TextSize::from_factor(1.3).unwrap());
        assert_eq!(settings.fonts.text.unwrap().family, "Inter");
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("size = 1.3"), "{text}");
        assert!(text.contains("id = \"inter\" # mine"), "{text}");
        for off_step in ["1.2", "true", "\"1.3\"", "2"] {
            fs::write(&path, format!("[fonts]\nsize = {off_step}\n")).unwrap();
            assert_eq!(
                read_settings(&path).unwrap().fonts.size,
                TextSize::default(),
                "{off_step}"
            );
        }
        fs::write(&path, "[fonts]\nsize = 1\n").unwrap();
        assert!(read_settings(&path).unwrap().fonts.size.is_default());
        let cleared = update_table(&path, FONTS, &[(FONT_SIZE, Entry::Absent)]).unwrap();
        assert!(cleared.fonts.size.is_default());
        assert!(!fs::read_to_string(&path).unwrap().contains("size"));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_terminal_prompt_round_trips_beside_the_others() {
        let path = scratch("terminal");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "[theme]\nscheme = \"nord\" # mine\n").unwrap();
        assert_eq!(read_settings(&path).unwrap().terminal.prompt, None);
        let settings =
            update_table(&path, TERMINAL, &[(PROMPT, Entry::Text("agnoster".into()))]).unwrap();
        assert_eq!(settings.terminal.prompt.as_deref(), Some("agnoster"));
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("[terminal]\nprompt = \"agnoster\"\n"),
            "{text}"
        );
        assert!(text.contains("scheme = \"nord\" # mine"), "{text}");
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_windows_table_defaults_on_and_round_trips_beside_the_others() {
        let path = scratch("windows");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "[theme]\nscheme = \"nord\" # mine\n").unwrap();
        assert_eq!(
            read_settings(&path).unwrap().windows,
            WindowsSetting::default()
        );
        let settings = update_table(
            &path,
            WINDOWS,
            &[
                (THROW, Entry::Flag(false)),
                (THROW_CARRY, Entry::Text("far".into())),
            ],
        )
        .unwrap();
        assert!(!settings.windows.throw);
        assert_eq!(settings.windows.throw_carry.as_deref(), Some("far"));
        assert!(settings.windows.press && settings.windows.focus_follows_pointer);
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("[windows]\nthrow = false\nthrow_carry = \"far\"\n"),
            "{text}"
        );
        assert!(text.contains("scheme = \"nord\" # mine"), "{text}");
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_pointer_table_round_trips_beside_the_others() {
        let path = scratch("pointer");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "[theme]\nscheme = \"nord\" # mine\n").unwrap();
        assert_eq!(
            read_settings(&path).unwrap().pointer,
            PointerSetting::default()
        );
        let settings = update_table(
            &path,
            POINTER,
            &[
                (POINTER_THEME, Entry::Text("phinger".into())),
                (POINTER_COLOUR, Entry::Text("custom".into())),
                (POINTER_FILL, Entry::Text("#112233".into())),
                (POINTER_OUTLINE, Entry::Text("#FFFFFF".into())),
                (POINTER_SIZE, Entry::Integer(48)),
            ],
        )
        .unwrap();
        assert_eq!(
            settings.pointer,
            PointerSetting {
                theme: Some("phinger".into()),
                colour: Some("custom".into()),
                fill: Some("#112233".into()),
                outline: Some("#FFFFFF".into()),
                size: Some(48),
            }
        );
        let cleared = update_table(
            &path,
            POINTER,
            &[
                (POINTER_COLOUR, Entry::Text("dark".into())),
                (POINTER_FILL, Entry::Absent),
                (POINTER_OUTLINE, Entry::Absent),
            ],
        )
        .unwrap();
        assert_eq!(cleared.pointer.fill, None);
        assert_eq!(cleared.pointer.size, Some(48));
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("[pointer]\ntheme = \"phinger\"\ncolour = \"dark\"\nsize = 48\n"),
            "{text}"
        );
        assert!(text.contains("scheme = \"nord\" # mine"), "{text}");
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_fingerprint_table_defaults_unlock_on_and_round_trips_its_names() {
        let path = scratch("fingerprint");
        assert_eq!(
            settings_or_default(&path).fingerprint,
            FingerprintSetting::default()
        );
        let names = vec![
            ("left-thumb".to_string(), "Work \"desk\"".to_string()),
            ("right-index-finger".to_string(), "Home".to_string()),
        ];
        let settings = update_table(
            &path,
            FINGERPRINT,
            &[
                (FINGERPRINT_UNLOCK, Entry::Flag(false)),
                (FINGERPRINT_NAMES, Entry::TextTable(names)),
            ],
        )
        .unwrap();
        assert!(!settings.fingerprint.unlock);
        assert_eq!(settings.fingerprint.names["left-thumb"], "Work \"desk\"");
        assert!(
            fs::read_to_string(&path)
                .unwrap()
                .contains("[fingerprint.names]")
        );
        let renamed = update_table(
            &path,
            FINGERPRINT,
            &[(
                FINGERPRINT_NAMES,
                Entry::TextTable(vec![("right-index-finger".into(), "Home".into())]),
            )],
        )
        .unwrap();
        assert_eq!(renamed.fingerprint.names.len(), 1);
        assert!(!renamed.fingerprint.unlock);
        let cleared =
            update_table(&path, FINGERPRINT, &[(FINGERPRINT_NAMES, Entry::Absent)]).unwrap();
        assert!(cleared.fingerprint.names.is_empty());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_broken_file_is_never_overwritten() {
        let path = scratch("broken");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "[theme\nscheme = ").unwrap();
        let refused = update_table(&path, THEME, &[("scheme", Entry::Text("nord".into()))]);
        assert!(matches!(refused, Err(SettingsError::Broken { .. })));
        assert_eq!(fs::read_to_string(&path).unwrap(), "[theme\nscheme = ");
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
