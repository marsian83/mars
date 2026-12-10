mod editing;
mod file_access;
mod keys;
mod reading;
mod table_values;
mod types;

pub(in crate::modules) use editing::{
    Edit, Entry, Update, WhenMissing, edited, update_table, update_table_if,
};
pub(in crate::modules) use file_access::settings_path;
pub(super) use file_access::{copied_tables, locked_folder};
pub(in crate::modules) use keys::{
    BAR, BAR_BACKGROUND, BAR_END, BAR_LOGO, BAR_NUMBERING, BAR_SHAPE, BAR_SOLID, BAR_START,
    BAR_WORKSPACES, BAR_ZERO_ICON, BATTERY, BATTERY_SAVER_BELOW, BATTERY_WARN_AT, BROWSER,
    BROWSER_SITES, CAMERA, CAMERA_CAMERAS, CAMERA_EACH, CAMERA_FPS, CAMERA_ORDER, CAMERA_PRESET,
    CAMERA_PRESETS, CAMERA_SELECTED, CAMERA_VALUES, CLOCK, CLOCK_HOURS24, CODE_FONT_TABLE,
    CORNER_LEVEL, CORNERS, FINGERPRINT, FINGERPRINT_NAMES, FINGERPRINT_UNLOCK, FLOATING_SNAP,
    FOCUS_FOLLOWS_POINTER, FOLLOW_THEME, FONT_FAMILY, FONT_ID, FONT_SIZE, FONTS, GAME_MODE, GLASS,
    GLASS_BEND, GLASS_BLUR, GLASS_DARKEN, GLASS_FOCUSED, GLASS_OTHERS, GLASS_RIM,
    HOLD_NOTIFICATIONS, IDLE, IDLE_DIM, IDLE_LID, IDLE_LOCK, IDLE_SCREEN_OFF, IDLE_SLEEP,
    KEEP_AWAKE, LAYOUT, MUTE_CLICKS, NIGHTLIGHT, NIGHTLIGHT_FROM, NIGHTLIGHT_SCHEDULE,
    NIGHTLIGHT_TO, NIGHTLIGHT_WARMTH, NOTIFICATIONS_VOLUME, OVERLAY, PANEL_BEND, PANEL_DARKEN,
    PANEL_EDGE, PANEL_GLASS, PANEL_GROUND, PANEL_RIM, PERFORMANCE_ON_BATTERY, POINTER,
    POINTER_COLOUR, POINTER_FILL, POINTER_OUTLINE, POINTER_SIZE, POINTER_THEME, PRESS, PROMPT,
    RENDER_SCALE, SCROLLING_FOCUS, SITES, SOLID_APPS, SOUND_PICKS, SOUNDS, SPACING, SYSTEM_VOLUME,
    TERMINAL, TEXT_FONT_TABLE, THROW, THROW_CARRY, TILING_NEW_WINDOW, TRANSLUCENT, UPSCALE,
    WINDOWS,
};
pub(in crate::modules) use reading::{read_settings, settings_or_default};
pub(in crate::modules) use types::{
    BarSetting, BatterySetting, BrowserSetting, CameraChoice, CameraSetting, CornersSetting,
    DEFAULT_STRENGTH, FingerprintSetting, FontChoice, FontsSetting, GameModeSetting, IdleSetting,
    NightlightSetting, PointerSetting, Settings, SettingsError, SoundsSetting, ThemeChoice,
    WallpaperSetting, WindowsSetting,
};

#[cfg(test)]
mod tests;
