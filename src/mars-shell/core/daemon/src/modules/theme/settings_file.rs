mod editing;
mod file_access;
mod game_mode;
mod id_set;
mod keys;
mod notifications;
mod reading;
mod table_values;
pub mod text_size;
mod types;

pub use editing::{
    Edit, Entry, Update, WhenMissing, edited, edited_from, update_table, update_table_if,
    your_pictures_entry,
};
pub use file_access::settings_path;
pub use file_access::{copied_tables, locked_folder};
pub use game_mode::{GameModeSetting, GamePicture, GraphicsChip, Overlay, OwnPicture, Upscale};
pub use id_set::{read_id_set, write_id_set};
pub use keys::{
    APPS, BAR, BAR_BACKGROUND, BAR_END, BAR_LOGO, BAR_NUMBERING, BAR_OFF, BAR_SHAPE, BAR_SHORTCUTS,
    BAR_SOLID, BAR_START, BAR_WORKSPACES, BAR_ZERO_ICON, BATTERY, BATTERY_SAVER_BELOW,
    BATTERY_WARN_AT, BROWSER, BROWSER_SITES, CAMERA, CAMERA_CAMERAS, CAMERA_EACH, CAMERA_FPS,
    CAMERA_ORDER, CAMERA_PRESET, CAMERA_PRESETS, CAMERA_SELECTED, CAMERA_VALUES, CLOCK, CLOCK_CITY,
    CLOCK_HOURS24, CLOCK_WEEK_START, CODE_FONT_TABLE, CORNER_LEVEL, CORNER_WEBSITES, CORNERS,
    FINGERPRINT, FINGERPRINT_NAMES, FINGERPRINT_UNLOCK, FLOATING_SNAP, FOCUS_FOLLOWS_POINTER,
    FOLLOW_THEME, FONT_FAMILY, FONT_ID, FONT_SIZE, FONTS, FRAME_LIMIT, GAME_MODE, GAME_MODE_GAMES,
    GLASS, GLASS_BEND, GLASS_BLUR, GLASS_DARKEN, GLASS_FOCUSED, GLASS_OTHERS, GLASS_RIM,
    GRAPHICS_CHIP, HOLD_NOTIFICATIONS, ICON_COLOR, IDLE, IDLE_BATTERY_TIMES, IDLE_CHARGER_TIMES,
    IDLE_DIM, IDLE_LID, IDLE_LOCK, IDLE_ON_BATTERY, IDLE_ON_CHARGER, IDLE_ONCE_LOCKED,
    IDLE_POWER_BUTTON, IDLE_SCREEN_OFF, IDLE_SLEEP, INPUT, INPUT_NUM_LOCK, INPUT_NUMBER_PAD,
    INPUT_SWAP_ALT_SUPER, INPUT_TOUCHPAD_SENSITIVITY, KEEP_AWAKE, LATEST_DLSS, LAYOUT, LOCK_SCREEN,
    LOCK_SCREEN_MESSAGE, LOCK_SCREEN_MUSIC, LOCK_SCREEN_NOTIFICATIONS, MUTE_CLICKS, NIGHT,
    NIGHT_DAYS, NIGHT_FROM, NIGHT_TO, NIGHTLIGHT, NIGHTLIGHT_FROM, NIGHTLIGHT_SCHEDULE,
    NIGHTLIGHT_TO, NIGHTLIGHT_WARMTH, NOTIFICATIONS, NOTIFICATIONS_VOLUME, OVERLAY, PANEL_BEND,
    PANEL_DARKEN, PANEL_EDGE, PANEL_GLASS, PANEL_GROUND, PANEL_RIM, PERFORMANCE_ON_BATTERY,
    POINTER, POINTER_COLOUR, POINTER_FILL, POINTER_OUTLINE, POINTER_SIZE, POINTER_THEME, PRESS,
    PROMPT, RENDER_SCALE, SCROLLING_FOCUS, SITES, SOLID_APPS, SOUND_PICKS, SOUNDS, SPACING,
    SYSTEM_VOLUME, TERMINAL, TEXT_FONT_TABLE, THROW, THROW_CARRY, TILING_NEW_WINDOW, TRANSLUCENT,
    UPSCALE, WHILE_SHARING, WINDOWS, YOURS,
};
pub use notifications::{LockedNotes, NotificationsSetting};
pub use reading::{read_settings, settings_or_default};
pub use types::{
    BarSetting, BatterySetting, BrowserSetting, CameraChoice, CameraSetting, ClockSetting,
    CornersSetting, DEFAULT_STRENGTH, EFFECT_PERCENTS, FingerprintSetting, FontChoice,
    FontsSetting, IconColor, IdleSetting, IdleTimes, InputSetting, LockScreenSetting,
    NightlightSetting, PointerSetting, Settings, SettingsError, SoundsSetting, ThemeChoice,
    WallpaperEffects, WallpaperSetting, WindowsSetting, YourPicture,
};

#[cfg(test)]
mod tests;
