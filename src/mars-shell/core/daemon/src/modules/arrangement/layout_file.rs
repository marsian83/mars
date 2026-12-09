use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::{Value, json};
use toml_edit::{DocumentMut, Item, Table, TomlError, value};

use super::device_places::{self, DeviceKey, Places};
use super::geometry::Point;
use super::identity::{ScreenId, SetKey};
use super::layout::Layout;
use super::screen::{self, Colour, Depth, Rotation, Screen, Use, Workspaces};

const LATEST: &str = "latest";
const CHOICES: &str = "choices";
const LAYOUTS: &str = "layouts";
const WAITING: &str = "waiting";
const DEVICES: &str = "devices";
const LID: &str = "lid";
const NEW_SCREEN: &str = "new_screen";
const REMEMBER: &str = "remember";
const QUIET_WHILE_MIRRORING: &str = "quiet_while_mirroring";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Lid {
    #[default]
    Keep,
    Sleep,
}

impl Lid {
    pub(super) const ALL: [Lid; 2] = [Lid::Keep, Lid::Sleep];

    #[must_use]
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Lid::Keep => "keep",
            Lid::Sleep => "sleep",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum NewScreen {
    #[default]
    Ask,
    Extend,
    Mirror,
}

impl NewScreen {
    pub(super) const ALL: [NewScreen; 3] = [NewScreen::Ask, NewScreen::Extend, NewScreen::Mirror];

    #[must_use]
    pub(super) fn as_str(self) -> &'static str {
        match self {
            NewScreen::Ask => "ask",
            NewScreen::Extend => "extend",
            NewScreen::Mirror => "mirror",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Choices {
    pub lid: Lid,
    pub new_screen: NewScreen,
    pub remember: bool,
    pub quiet_while_mirroring: bool,
}

impl Default for Choices {
    fn default() -> Choices {
        Choices {
            lid: Lid::Keep,
            new_screen: NewScreen::Ask,
            remember: true,
            quiet_while_mirroring: true,
        }
    }
}

impl Choices {
    #[must_use]
    pub(super) fn to_json(self) -> Value {
        json!({
            LID: self.lid.as_str(),
            NEW_SCREEN: self.new_screen.as_str(),
            REMEMBER: self.remember,
            QUIET_WHILE_MIRRORING: self.quiet_while_mirroring,
        })
    }

    pub(super) fn chosen(mut self, args: &Value) -> Result<Choices, String> {
        let mut named = 0;
        if let Some(lid) = args.get(LID) {
            self.lid = lid
                .as_str()
                .and_then(|name| screen::named(&Lid::ALL, name, Lid::as_str))
                .ok_or("lid: keep or sleep")?;
            named += 1;
        }
        if let Some(new_screen) = args.get(NEW_SCREEN) {
            self.new_screen = new_screen
                .as_str()
                .and_then(|name| screen::named(&NewScreen::ALL, name, NewScreen::as_str))
                .ok_or("new_screen: ask, extend or mirror")?;
            named += 1;
        }
        for (key, flag) in [
            (REMEMBER, &mut self.remember),
            (QUIET_WHILE_MIRRORING, &mut self.quiet_while_mirroring),
        ] {
            if let Some(asked) = args.get(key) {
                *flag = asked.as_bool().ok_or(format!("{key}: true or false"))?;
                named += 1;
            }
        }
        if named == 0 {
            return Err("one of lid, new_screen, remember, quiet_while_mirroring".into());
        }
        Ok(self)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Remembered {
    pub choices: Choices,
    pub latest: Option<SetKey>,
    pub layouts: BTreeMap<SetKey, Layout>,
    pub waiting: BTreeMap<String, Screen>,
    pub devices: Places,
}

impl Remembered {
    pub(super) fn keep(&mut self, set: &SetKey, layout: &Layout) {
        if !self.choices.remember {
            self.layouts.clear();
        }
        self.layouts.insert(set.clone(), layout.clone());
        self.latest = Some(set.clone());
    }

    #[must_use]
    pub(super) fn latest_layout(&self) -> Option<&Layout> {
        self.layouts.get(self.latest.as_ref()?)
    }

    #[must_use]
    pub(super) fn remembered(&self, set: &SetKey) -> Option<&Layout> {
        let wanted = self.choices.remember || self.latest.as_ref() == Some(set);
        wanted.then(|| self.layouts.get(set)).flatten()
    }
}

#[must_use]
pub(super) fn text_of(remembered: &Remembered) -> String {
    let mut document = DocumentMut::new();
    if let Some(latest) = &remembered.latest {
        document.insert(LATEST, value(latest.0.as_str()));
    }
    let choices = remembered.choices;
    let mut table = Table::new();
    table.insert(LID, value(choices.lid.as_str()));
    table.insert(NEW_SCREEN, value(choices.new_screen.as_str()));
    table.insert(REMEMBER, value(choices.remember));
    table.insert(QUIET_WHILE_MIRRORING, value(choices.quiet_while_mirroring));
    document.insert(CHOICES, Item::Table(table));
    let mut layouts = implicit_table();
    for (set, layout) in &remembered.layouts {
        let mut screens = implicit_table();
        for (id, screen) in &layout.screens {
            screens.insert(&id.0, Item::Table(screen_table(screen)));
        }
        layouts.insert(&set.0, Item::Table(screens));
    }
    document.insert(LAYOUTS, Item::Table(layouts));
    if !remembered.waiting.is_empty() {
        let mut waiting = implicit_table();
        for (connector, screen) in &remembered.waiting {
            waiting.insert(connector, Item::Table(screen_table(screen)));
        }
        document.insert(WAITING, Item::Table(waiting));
    }
    if !remembered.devices.is_empty() {
        let mut devices = implicit_table();
        for (key, place) in remembered.devices.iter() {
            devices.insert(&key.0, Item::Table(device_places::table_of(place)));
        }
        document.insert(DEVICES, Item::Table(devices));
    }
    document.to_string()
}

fn implicit_table() -> Table {
    let mut table = Table::new();
    table.set_implicit(true);
    table
}

fn screen_table(screen: &Screen) -> Table {
    let mut table = Table::new();
    table.insert("connector", value(screen.connector.as_str()));
    table.insert("use", value(screen.use_as.as_str()));
    table.insert("x", value(i64::from(screen.at.x)));
    table.insert("y", value(i64::from(screen.at.y)));
    table.insert("scale", value(screen.scale));
    table.insert("mode", value(screen.mode.to_string()));
    table.insert("rotation", value(i64::from(screen.rotation.degrees())));
    table.insert("smooth", value(screen.smooth));
    table.insert("colour", value(screen.colour.as_str()));
    table.insert("depth", value(i64::from(screen.depth.bits())));
    table.insert("hdr", value(screen.hdr));
    table.insert("workspaces", value(screen.workspaces.as_str()));
    if let Some(profile) = screen.profile.as_ref().and_then(|path| path.to_str()) {
        table.insert("profile", value(profile));
    }
    table
}

pub(super) fn parsed(text: &str) -> Result<Remembered, TomlError> {
    let document: DocumentMut = text.parse()?;
    let choices_table = document.get(CHOICES).and_then(Item::as_table);
    let defaults = Choices::default();
    let text_in = |key: &str| choices_table.and_then(|table| table.get(key)?.as_str());
    let flag_in = |key: &str| choices_table.and_then(|table| table.get(key)?.as_bool());
    let choices = Choices {
        lid: text_in(LID)
            .and_then(|name| screen::named(&Lid::ALL, name, Lid::as_str))
            .unwrap_or(defaults.lid),
        new_screen: text_in(NEW_SCREEN)
            .and_then(|name| screen::named(&NewScreen::ALL, name, NewScreen::as_str))
            .unwrap_or(defaults.new_screen),
        remember: flag_in(REMEMBER).unwrap_or(defaults.remember),
        quiet_while_mirroring: flag_in(QUIET_WHILE_MIRRORING)
            .unwrap_or(defaults.quiet_while_mirroring),
    };
    let tables_in = |key: &str| {
        document
            .get(key)
            .and_then(Item::as_table)
            .into_iter()
            .flat_map(|table| table.iter())
            .filter_map(|(name, item)| Some((name.to_string(), item.as_table()?)))
            .collect::<Vec<(String, &Table)>>()
    };
    let layouts = tables_in(LAYOUTS)
        .into_iter()
        .map(|(set, screens)| {
            let screens = screens
                .iter()
                .filter_map(|(id, item)| Some((ScreenId(id.into()), screen_in(item.as_table()?)?)))
                .collect();
            (SetKey(set), Layout { screens })
        })
        .collect();
    let waiting = tables_in(WAITING)
        .into_iter()
        .filter_map(|(connector, table)| Some((connector, screen_in(table)?)))
        .collect();
    let devices = tables_in(DEVICES)
        .into_iter()
        .filter_map(|(key, table)| Some((DeviceKey(key), device_places::place_in(table)?)))
        .collect();
    Ok(Remembered {
        choices,
        latest: document
            .get(LATEST)
            .and_then(Item::as_str)
            .map(|set| SetKey(set.into())),
        layouts,
        waiting,
        devices,
    })
}

fn screen_in(table: &Table) -> Option<Screen> {
    let text = |key: &str| table.get(key)?.as_str();
    let integer = |key: &str| table.get(key)?.as_integer();
    let number = |key: &str| {
        let item = table.get(key)?;
        item.as_float()
            .or_else(|| item.as_integer().map(|whole| whole as f64))
    };
    let flag = |key: &str| table.get(key)?.as_bool();
    let position = |key: &str| integer(key).and_then(|whole| i32::try_from(whole).ok());
    Some(Screen {
        connector: text("connector")?.to_string(),
        use_as: screen::named(&Use::ALL, text("use")?, Use::as_str)?,
        at: Point {
            x: position("x").unwrap_or_default(),
            y: position("y").unwrap_or_default(),
        },
        scale: number("scale").filter(|scale| *scale > 0.0)?,
        mode: text("mode")?.parse().ok()?,
        rotation: Rotation::ALL
            .into_iter()
            .find(|rotation| Some(i64::from(rotation.degrees())) == integer("rotation"))
            .unwrap_or(Rotation::Upright),
        smooth: flag("smooth").unwrap_or(false),
        colour: text("colour")
            .and_then(|name| screen::named(&Colour::ALL, name, Colour::as_str))
            .unwrap_or(Colour::Vivid),
        depth: Depth::ALL
            .into_iter()
            .find(|depth| Some(i64::from(depth.bits())) == integer("depth"))
            .unwrap_or(Depth::Eight),
        hdr: flag("hdr").unwrap_or(false),
        profile: text("profile").map(PathBuf::from),
        workspaces: text("workspaces")
            .and_then(|name| screen::named(&Workspaces::ALL, name, Workspaces::as_str))
            .unwrap_or(Workspaces::Any),
    })
}

#[cfg(test)]
mod tests;
