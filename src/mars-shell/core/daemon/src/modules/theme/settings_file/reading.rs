use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use toml_edit::{DocumentMut, Item, Table};

use super::file_access::document;
use super::flash_colour::FlashColour;
use super::game_mode::game_mode_in;
use super::keys::SCROLL_TO_TOP;
use super::keys::{
    ACCESSIBILITY, ACCESSIBILITY_FLASH, ACCESSIBILITY_FLASH_COLOUR, ACCESSIBILITY_REDUCE_MOTION,
    ACCESSIBILITY_REDUCE_TRANSPARENCY, ACCESSIBILITY_SAME_SOUND, ACCESSIBILITY_ZOOM_KEYS, APPS,
    BAR, BAR_BACKGROUND, BAR_END, BAR_LOGO, BAR_NUMBERING, BAR_OFF, BAR_SHAPE, BAR_SHORTCUTS,
    BAR_SOLID, BAR_START, BAR_WORKSPACES, BAR_ZERO_ICON, BATTERY, BATTERY_SAVER_BELOW,
    BATTERY_WARN_AT, BROWSER, CAMERA, CAMERA_EACH, CAMERA_FPS, CAMERA_ORDER, CAMERA_OWN_PRESETS,
    CAMERA_PRESET, CAMERA_SELECTED, CAMERA_VALUES, CLOCK, CLOCK_CITY, CLOCK_HOURS24,
    CLOCK_WEEK_START, CODE_FONT, CORNER_LEVEL, CORNER_WEBSITES, CORNERS, FEATURE, FILE_MANAGER,
    FILES, FINGERPRINT, FINGERPRINT_NAMES, FINGERPRINT_UNLOCK, FLOATING_SNAP,
    FOCUS_FOLLOWS_POINTER, FOLLOW_THEME, FONT_FAMILY, FONT_ID, FONT_SIZE, FONTS, GAME_MODE, GLASS,
    GLASS_BEND, GLASS_BLUR, GLASS_DARKEN, GLASS_FOCUSED, GLASS_OTHERS, GLASS_RIM, ICON_COLOR, IDLE,
    IDLE_BATTERY_TIMES, IDLE_CHARGER_TIMES, IDLE_DIM, IDLE_LID, IDLE_LOCK, IDLE_ONCE_LOCKED,
    IDLE_POWER_BUTTON, IDLE_SCREEN_OFF, IDLE_SLEEP, INPUT, INPUT_NUM_LOCK, INPUT_NUMBER_PAD,
    INPUT_SWAP_ALT_SUPER, INPUT_TOUCHPAD_SENSITIVITY, LAYOUT, LOCK_SCREEN, LOCK_SCREEN_MESSAGE,
    LOCK_SCREEN_MUSIC, NIGHTLIGHT, NIGHTLIGHT_FROM, NIGHTLIGHT_LATITUDE, NIGHTLIGHT_LONGITUDE,
    NIGHTLIGHT_SCHEDULE, NIGHTLIGHT_TO, NIGHTLIGHT_WARMTH, NOTIFICATIONS, NOTIFICATIONS_VOLUME,
    PANEL_BEND, PANEL_DARKEN, PANEL_EDGE, PANEL_GLASS, PANEL_GROUND, PANEL_RIM, POINTER,
    POINTER_COLOUR, POINTER_FILL, POINTER_OUTLINE, POINTER_SIZE, POINTER_THEME, PRESS, PROMPT,
    SCROLLING_FOCUS, SITE, SITES, SOLID_APPS, SOUNDS, SPACING, SWITCHER, SYSTEM_VOLUME, TERMINAL,
    TERMINAL_ASK_BEFORE_CLOSING, TERMINAL_COLOUR, TERMINAL_COPY_ON_SELECT, TERMINAL_CURSOR,
    TERMINAL_CURSOR_BLINK, TERMINAL_NOTIFY, TERMINAL_NOTIFY_AFTER, TERMINAL_PROMPT_BASH,
    TERMINAL_PROMPT_FISH, TERMINAL_RIGHT_CLICK, TERMINAL_SUGGEST, TERMINAL_TEXT_SIZE, TEXT_FONT,
    THEME, THROW, THROW_CARRY, TILING_NEW_WINDOW, TRANSLUCENT, WALLPAPER, WINDOWS,
};
use super::notifications::{locked_notes_in, notifications_in};
use super::table_values::{
    favourites_in, flag_in, flags_of, flags_under, integer_in, integers_in, number_in, picks_in,
    text_in, texts_in, your_pictures_in,
};
use super::text_size::TextSize;
use super::types::TopButton;
use super::types::{
    AccessibilitySetting, AppsSetting, BarSetting, BatterySetting, BrowserSetting, CameraChoice,
    CameraSetting, ClockSetting, CornersSetting, DEFAULT_NOTIFICATIONS_VOLUME,
    DEFAULT_SYSTEM_VOLUME, EFFECT_PERCENTS, FilesSetting, FingerprintSetting, FontChoice,
    FontsSetting, IconColor, IdleSetting, IdleTimes, InputSetting, LockScreenSetting,
    NightlightSetting, PointerSetting, Settings, SettingsError, SoundsSetting, TerminalSetting,
    ThemeChoice, WallpaperEffects, WallpaperSetting, WindowsSetting,
};

pub fn read_settings(path: &Path) -> Result<Settings, SettingsError> {
    Ok(settings_in(&document(path)?))
}

pub(super) fn settings_in(document: &DocumentMut) -> Settings {
    let theme = document.get(THEME).and_then(Item::as_table);
    let sounds = document.get(SOUNDS).and_then(Item::as_table);
    let browser = document.get(BROWSER).and_then(Item::as_table);
    let game_mode = document.get(GAME_MODE).and_then(Item::as_table);
    let browser_defaults = BrowserSetting::default();
    Settings {
        theme: ThemeChoice {
            scheme: text_in(theme, "scheme"),
            accent: text_in(theme, "accent"),
        },
        wallpaper: wallpaper_in(document.get(WALLPAPER).and_then(Item::as_table)),
        sounds: SoundsSetting {
            theme: text_in(sounds, "theme"),
            notifications_volume: number_in(sounds, NOTIFICATIONS_VOLUME)
                .unwrap_or(DEFAULT_NOTIFICATIONS_VOLUME),
            system_volume: number_in(sounds, SYSTEM_VOLUME).unwrap_or(DEFAULT_SYSTEM_VOLUME),
            picks: picks_in(sounds),
        },
        apps: apps_in(document.get(APPS).and_then(Item::as_table)),
        browser: BrowserSetting {
            follow_theme: flag_in(browser, FOLLOW_THEME).unwrap_or(browser_defaults.follow_theme),
            translucent: flag_in(browser, TRANSLUCENT).unwrap_or(browser_defaults.translucent),
            sites: flag_in(browser, SITES).unwrap_or(browser_defaults.sites),
            site: flags_under(browser, SITE),
            feature: flags_under(browser, FEATURE),
            scroll_to_top: top_button_in(browser),
        },
        game_mode: game_mode_in(game_mode),
        fonts: fonts_in(document.get(FONTS).and_then(Item::as_table)),
        camera: camera_in(document.get(CAMERA).and_then(Item::as_table)),
        windows: windows_in(document.get(WINDOWS).and_then(Item::as_table)),
        files: FilesSetting {
            file_manager: flag_in(document.get(FILES).and_then(Item::as_table), FILE_MANAGER)
                .unwrap_or(FilesSetting::default().file_manager),
        },
        terminal: terminal_in(document.get(TERMINAL).and_then(Item::as_table)),
        corners: corners_in(document.get(CORNERS).and_then(Item::as_table)),
        pointer: pointer_in(document.get(POINTER).and_then(Item::as_table)),
        bar: bar_in(document.get(BAR).and_then(Item::as_table)),
        clock: clock_in(document.get(CLOCK).and_then(Item::as_table)),
        idle: idle_in(document.get(IDLE).and_then(Item::as_table)),
        lock_screen: lock_screen_in(document.get(LOCK_SCREEN).and_then(Item::as_table)),
        notifications: notifications_in(document.get(NOTIFICATIONS).and_then(Item::as_table)),
        battery: battery_in(document.get(BATTERY).and_then(Item::as_table)),
        nightlight: nightlight_in(document.get(NIGHTLIGHT).and_then(Item::as_table)),
        fingerprint: fingerprint_in(document.get(FINGERPRINT).and_then(Item::as_table)),
        input: input_in(document.get(INPUT).and_then(Item::as_table)),
        accessibility: accessibility_in(document.get(ACCESSIBILITY).and_then(Item::as_table)),
    }
}

fn accessibility_in(table: Option<&Table>) -> AccessibilitySetting {
    AccessibilitySetting {
        reduce_motion: flag_in(table, ACCESSIBILITY_REDUCE_MOTION).unwrap_or_default(),
        reduce_transparency: flag_in(table, ACCESSIBILITY_REDUCE_TRANSPARENCY).unwrap_or_default(),
        zoom_keys: flag_in(table, ACCESSIBILITY_ZOOM_KEYS).unwrap_or_default(),
        same_sound: flag_in(table, ACCESSIBILITY_SAME_SOUND).unwrap_or_default(),
        flash: flag_in(table, ACCESSIBILITY_FLASH).unwrap_or_default(),
        flash_colour: text_in(table, ACCESSIBILITY_FLASH_COLOUR)
            .and_then(|name| FlashColour::named(&name))
            .unwrap_or_default(),
    }
}

fn clock_in(table: Option<&Table>) -> ClockSetting {
    ClockSetting {
        hours24: flag_in(table, CLOCK_HOURS24).unwrap_or(ClockSetting::default().hours24),
        week_start: text_in(table, CLOCK_WEEK_START),
        city: text_in(table, CLOCK_CITY),
    }
}

fn input_in(table: Option<&Table>) -> InputSetting {
    InputSetting {
        num_lock: flag_in(table, INPUT_NUM_LOCK).unwrap_or_default(),
        number_pad: flag_in(table, INPUT_NUMBER_PAD).unwrap_or_default(),
        swap_alt_super: text_in(table, INPUT_SWAP_ALT_SUPER),
        touchpad_sensitivity: number_in(table, INPUT_TOUCHPAD_SENSITIVITY),
    }
}

fn wallpaper_in(table: Option<&Table>) -> WallpaperSetting {
    let defaults = WallpaperSetting::default();
    let yours = your_pictures_in(table);
    WallpaperSetting {
        file: text_in(table, "file").map(PathBuf::from),
        original: text_in(table, "original").map(PathBuf::from),
        origin: text_in(table, "origin"),
        name: text_in(table, "name"),
        made_for: text_in(table, "made_for"),
        strength: number_in(table, "strength").unwrap_or(defaults.strength),
        favourites: favourites_in(table),
        follow: flag_in(table, "follow").unwrap_or(defaults.follow),
        effects: WallpaperEffects {
            darken: effect_in(table, "darken").unwrap_or(defaults.effects.darken),
            blur: effect_in(table, "blur").unwrap_or(defaults.effects.blur),
        },
        yours_unreadable: yours.is_none(),
        yours: yours.unwrap_or_default(),
    }
}

fn effect_in(table: Option<&Table>, key: &str) -> Option<i64> {
    integer_in(table, key)
        .map(|percent| percent.clamp(*EFFECT_PERCENTS.start(), *EFFECT_PERCENTS.end()))
}

fn terminal_in(table: Option<&Table>) -> TerminalSetting {
    TerminalSetting {
        prompt: text_in(table, PROMPT),
        prompt_fish: text_in(table, TERMINAL_PROMPT_FISH),
        prompt_bash: text_in(table, TERMINAL_PROMPT_BASH),
        text_size: text_in(table, TERMINAL_TEXT_SIZE),
        cursor: text_in(table, TERMINAL_CURSOR),
        cursor_blink: flag_in(table, TERMINAL_CURSOR_BLINK),
        suggest: flag_in(table, TERMINAL_SUGGEST),
        colour: flag_in(table, TERMINAL_COLOUR),
        copy_on_select: flag_in(table, TERMINAL_COPY_ON_SELECT),
        right_click: text_in(table, TERMINAL_RIGHT_CLICK),
        notify: flag_in(table, TERMINAL_NOTIFY),
        notify_after: integer_in(table, TERMINAL_NOTIFY_AFTER),
        ask_before_closing: flag_in(table, TERMINAL_ASK_BEFORE_CLOSING),
    }
}

fn top_button_in(browser: Option<&Table>) -> TopButton {
    let features = browser
        .and_then(|table| table.get(FEATURE))
        .and_then(Item::as_table);
    if flag_in(features, SCROLL_TO_TOP) == Some(false) {
        return TopButton::Nowhere;
    }
    text_in(features, SCROLL_TO_TOP)
        .and_then(|name| TopButton::from_name(&name))
        .unwrap_or_default()
}

fn apps_in(table: Option<&Table>) -> AppsSetting {
    AppsSetting {
        follow_theme: flag_in(table, FOLLOW_THEME).unwrap_or(AppsSetting::default().follow_theme),
        icon_color: text_in(table, ICON_COLOR)
            .and_then(|name| IconColor::from_name(&name))
            .unwrap_or_default(),
    }
}

pub(super) fn fingerprint_in(table: Option<&Table>) -> FingerprintSetting {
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

pub(super) fn nightlight_in(table: Option<&Table>) -> NightlightSetting {
    NightlightSetting {
        schedule: text_in(table, NIGHTLIGHT_SCHEDULE),
        from: text_in(table, NIGHTLIGHT_FROM),
        to: text_in(table, NIGHTLIGHT_TO),
        warmth: integer_in(table, NIGHTLIGHT_WARMTH),
        latitude: number_in(table, NIGHTLIGHT_LATITUDE),
        longitude: number_in(table, NIGHTLIGHT_LONGITUDE),
    }
}

pub(super) fn idle_in(table: Option<&Table>) -> IdleSetting {
    let under = |key: &str| table.and_then(|idle| idle.get(key)?.as_table());
    IdleSetting {
        both: idle_times_in(table),
        on_battery: idle_times_in(under(IDLE_BATTERY_TIMES)),
        on_charger: idle_times_in(under(IDLE_CHARGER_TIMES)),
        lid: text_in(table, IDLE_LID),
        battery_lid: text_in(under(IDLE_BATTERY_TIMES), IDLE_LID),
        charger_lid: text_in(under(IDLE_CHARGER_TIMES), IDLE_LID),
        power_button: text_in(table, IDLE_POWER_BUTTON),
        once_locked: integer_in(table, IDLE_ONCE_LOCKED),
    }
}

fn lock_screen_in(table: Option<&Table>) -> LockScreenSetting {
    LockScreenSetting {
        message: text_in(table, LOCK_SCREEN_MESSAGE),
        music: flag_in(table, LOCK_SCREEN_MUSIC),
        notifications: locked_notes_in(table),
    }
}

fn idle_times_in(table: Option<&Table>) -> IdleTimes {
    IdleTimes {
        dim: integer_in(table, IDLE_DIM),
        lock: integer_in(table, IDLE_LOCK),
        screen_off: integer_in(table, IDLE_SCREEN_OFF),
        sleep: integer_in(table, IDLE_SLEEP),
    }
}

pub(super) fn battery_in(table: Option<&Table>) -> BatterySetting {
    BatterySetting {
        warn_at: integer_in(table, BATTERY_WARN_AT),
        saver_below: integer_in(table, BATTERY_SAVER_BELOW),
    }
}

pub(super) fn corners_in(table: Option<&Table>) -> CornersSetting {
    CornersSetting {
        sizes: integers_in(table),
        level: text_in(table, CORNER_LEVEL),
        websites: flag_in(table, CORNER_WEBSITES).unwrap_or(false),
    }
}

pub(super) fn bar_in(table: Option<&Table>) -> BarSetting {
    BarSetting {
        background: text_in(table, BAR_BACKGROUND),
        shape: text_in(table, BAR_SHAPE),
        solid: flag_in(table, BAR_SOLID),
        shortcuts: flag_in(table, BAR_SHORTCUTS),
        numbering: text_in(table, BAR_NUMBERING),
        zero_icon: text_in(table, BAR_ZERO_ICON),
        workspaces: text_in(table, BAR_WORKSPACES),
        logo: text_in(table, BAR_LOGO),
        start: texts_in(table, BAR_START),
        end: texts_in(table, BAR_END),
        off: texts_in(table, BAR_OFF),
    }
}

pub(super) fn pointer_in(table: Option<&Table>) -> PointerSetting {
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

fn camera_choice_in(table: Option<&Table>) -> CameraChoice {
    CameraChoice {
        preset: text_in(table, CAMERA_PRESET),
        fps: integer_in(table, CAMERA_FPS),
        values: integers_in(table.and_then(|table| table.get(CAMERA_VALUES)?.as_table())),
        flags: table.map_or_else(BTreeMap::new, flags_of),
    }
}

pub(super) fn camera_in(camera: Option<&Table>) -> CameraSetting {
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

pub(super) fn fonts_in(fonts: Option<&Table>) -> FontsSetting {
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

pub(super) fn windows_in(table: Option<&Table>) -> WindowsSetting {
    let defaults = WindowsSetting::default();
    WindowsSetting {
        press: flag_in(table, PRESS).unwrap_or(defaults.press),
        throw: flag_in(table, THROW).unwrap_or(defaults.throw),
        throw_carry: text_in(table, THROW_CARRY),
        focus_follows_pointer: flag_in(table, FOCUS_FOLLOWS_POINTER)
            .unwrap_or(defaults.focus_follows_pointer),
        spacing: text_in(table, SPACING),
        layout: text_in(table, LAYOUT),
        tiling_new_window: text_in(table, TILING_NEW_WINDOW),
        scrolling_focus: text_in(table, SCROLLING_FOCUS),
        switcher: text_in(table, SWITCHER),
        floating_snap: flag_in(table, FLOATING_SNAP),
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

#[must_use]
pub fn settings_or_default(path: &Path) -> Settings {
    read_settings(path).unwrap_or_else(|error| {
        log::warn!("{error}");
        Settings::default()
    })
}
