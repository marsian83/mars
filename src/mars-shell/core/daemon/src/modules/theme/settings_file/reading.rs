use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use toml_edit::{DocumentMut, Item, Table};

use super::file_access::document;
use super::keys::{
    APPS, BAR, BAR_BACKGROUND, BAR_END, BAR_LOGO, BAR_NUMBERING, BAR_SHAPE, BAR_SOLID, BAR_START,
    BAR_WORKSPACES, BAR_ZERO_ICON, BATTERY, BATTERY_SAVER_BELOW, BATTERY_WARN_AT, BROWSER, CAMERA,
    CAMERA_EACH, CAMERA_FPS, CAMERA_ORDER, CAMERA_OWN_PRESETS, CAMERA_PRESET, CAMERA_SELECTED,
    CAMERA_VALUES, CLOCK, CLOCK_HOURS24, CODE_FONT, CORNER_LEVEL, CORNER_WEBSITES, CORNERS,
    FILE_MANAGER, FILES, FINGERPRINT, FINGERPRINT_NAMES, FINGERPRINT_UNLOCK, FLOATING_SNAP,
    FOCUS_FOLLOWS_POINTER, FOLLOW_THEME, FONT_FAMILY, FONT_ID, FONT_SIZE, FONTS, GAME_MODE, GLASS,
    GLASS_BEND, GLASS_BLUR, GLASS_DARKEN, GLASS_FOCUSED, GLASS_OTHERS, GLASS_RIM,
    HOLD_NOTIFICATIONS, ICON_COLOR, IDLE, IDLE_DIM, IDLE_LID, IDLE_LOCK, IDLE_SCREEN_OFF,
    IDLE_SLEEP, KEEP_AWAKE, LAYOUT, MUTE_CLICKS, NIGHTLIGHT, NIGHTLIGHT_FROM, NIGHTLIGHT_LATITUDE,
    NIGHTLIGHT_LONGITUDE, NIGHTLIGHT_SCHEDULE, NIGHTLIGHT_TO, NIGHTLIGHT_WARMTH,
    NOTIFICATIONS_VOLUME, OVERLAY, PANEL_BEND, PANEL_DARKEN, PANEL_EDGE, PANEL_GLASS, PANEL_GROUND,
    PANEL_RIM, PERFORMANCE_ON_BATTERY, POINTER, POINTER_COLOUR, POINTER_FILL, POINTER_OUTLINE,
    POINTER_SIZE, POINTER_THEME, PRESS, PROMPT, RENDER_SCALE, SCROLLING_FOCUS, SITE, SITES,
    SOLID_APPS, SOUNDS, SPACING, SYSTEM_VOLUME, TERMINAL, TEXT_FONT, THEME, THROW, THROW_CARRY,
    TILING_NEW_WINDOW, TRANSLUCENT, UPSCALE, WALLPAPER, WINDOWS,
};
use super::table_values::{
    favourites_in, flag_in, flags_of, flags_under, integer_in, integers_in, number_in, picks_in,
    text_in, texts_in,
};
use super::text_size::TextSize;
use super::types::{
    AppsSetting, BarSetting, BatterySetting, BrowserSetting, CameraChoice, CameraSetting,
    ClockSetting, CornersSetting, DEFAULT_SOUND_VOLUME, FilesSetting, FingerprintSetting,
    FontChoice, FontsSetting, GameModeSetting, IconColor, IdleSetting, NightlightSetting,
    PointerSetting, Settings, SettingsError, SoundsSetting, TerminalSetting, ThemeChoice,
    WallpaperSetting, WindowsSetting,
};

pub fn read_settings(path: &Path) -> Result<Settings, SettingsError> {
    Ok(settings_in(&document(path)?))
}

pub(super) fn settings_in(document: &DocumentMut) -> Settings {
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
        apps: apps_in(document.get(APPS).and_then(Item::as_table)),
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
        corners: corners_in(document.get(CORNERS).and_then(Item::as_table)),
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
    IdleSetting {
        dim: integer_in(table, IDLE_DIM),
        lock: integer_in(table, IDLE_LOCK),
        screen_off: integer_in(table, IDLE_SCREEN_OFF),
        sleep: integer_in(table, IDLE_SLEEP),
        lid: text_in(table, IDLE_LID),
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
        numbering: text_in(table, BAR_NUMBERING),
        zero_icon: text_in(table, BAR_ZERO_ICON),
        workspaces: text_in(table, BAR_WORKSPACES),
        logo: text_in(table, BAR_LOGO),
        start: texts_in(table, BAR_START),
        end: texts_in(table, BAR_END),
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

pub(super) fn game_mode_in(table: Option<&Table>) -> GameModeSetting {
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
pub fn settings_or_default(path: &Path) -> Settings {
    read_settings(path).unwrap_or_else(|error| {
        log::warn!("{error}");
        Settings::default()
    })
}
