use serde_json::{Value, json};

use super::autostart_file::{AutostartFile, EXEC};
use super::found::Found;
use super::places::Places;
use super::would_start::{Start, would_start, would_start_shown};
use crate::util::desktop;
use crate::util::desktop::{AppIndex, Entry};
use crate::util::shell_words::shell_argv;

const NAME: &str = "Name";
const ICON: &str = "Icon";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Origin {
    System,
    App,
    You,
}

impl Origin {
    fn as_str(self) -> &'static str {
        match self {
            Origin::System => "system",
            Origin::App => "app",
            Origin::You => "you",
        }
    }
}

pub(super) struct Listed<'found> {
    pub found: &'found Found,
    pub body: &'found AutostartFile,
    pub origin: Origin,
    pub on: bool,
    pub installed: bool,
}

#[must_use]
pub(super) fn starts_at_login(found: &Found, places: &Places) -> bool {
    found
        .in_effect()
        .is_some_and(|file| would_start(file, &places.session()) == Start::Runs)
}

#[must_use]
pub(super) fn listed<'found>(
    found: &'found Found,
    places: &Places,
    apps: &AppIndex,
) -> Option<Listed<'found>> {
    let on = starts_at_login(found, places);
    let Some(user) = &found.user else {
        let body = found.system.first()?;
        return on.then_some(Listed {
            found,
            body,
            origin: Origin::System,
            on,
            installed: true,
        });
    };
    let (body, origin) = if user.is_stub() {
        (found.system.first()?, Origin::System)
    } else if user.added_by_mars() {
        (user, Origin::You)
    } else if found.system.is_empty() {
        (user, Origin::App)
    } else {
        (user, Origin::System)
    };
    let session = places.session();
    let installed = match would_start_shown(body, &session) {
        Start::Runs => origin != Origin::You || apps.entry(&found.name).is_some(),
        Start::NotInstalled if !user.is_stub() => found
            .system
            .first()
            .is_some_and(|twin| would_start_shown(twin, &session) == Start::Runs),
        Start::NotInstalled | Start::Never | Start::Hidden => return None,
    };
    Some(Listed {
        found,
        body,
        origin,
        on: on && installed,
        installed,
    })
}

impl Listed<'_> {
    #[must_use]
    pub(super) fn copy_runs(&self, places: &Places) -> bool {
        self.found.user.as_ref().is_some_and(|user| {
            !user.is_stub() && would_start_shown(user, &places.session()) == Start::Runs
        })
    }

    #[must_use]
    pub(super) fn removable(&self) -> bool {
        self.found.user.as_ref().is_some_and(|user| !user.is_stub())
            && (self.origin == Origin::You || !self.installed)
    }

    #[must_use]
    pub(super) fn name(&self, places: &Places) -> String {
        desktop::localized(&self.body.fields, NAME, &places.languages)
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| self.found.unit_stem().to_string())
    }

    #[must_use]
    pub(super) fn app<'index>(
        &self,
        places: &Places,
        apps: &'index AppIndex,
    ) -> Option<&'index Entry> {
        let by_name = self
            .found
            .desktop_ids()
            .iter()
            .find_map(|id| apps.entry(id));
        by_name.or_else(|| {
            let command = shell_argv(self.body.field(EXEC)?)?;
            apps.started_by(&command)
                .filter(|app| app.should_show(&places.desktops))
        })
    }

    #[must_use]
    pub(super) fn to_json(&self, places: &Places, apps: &AppIndex) -> Value {
        let icon = desktop::localized(&self.body.fields, ICON, &places.languages)
            .filter(|icon| !icon.is_empty())
            .map(|icon| desktop::icon_string(&icon));
        json!({
            "id": self.found.name,
            "name": self.name(places),
            "icon": icon,
            "on": self.on,
            "origin": self.origin.as_str(),
            "installed": self.installed,
            "removable": self.removable(),
            "app": self.app(places, apps).map(|app| app.id.as_str()),
        })
    }
}
