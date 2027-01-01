use std::collections::HashMap;

use futures_util::StreamExt;

use super::commands::{Asked, Started, asked_of, tell_started};
use crate::hub::Hub;
use crate::util;
use crate::util::app_scope;
use crate::util::desktop;
use crate::util::icon_rect::IconRect;
use crate::util::user_manager::{UnitChange, UserManager};

#[derive(Debug, PartialEq, Eq)]
struct Starting {
    desktop_id: String,
    asked: Asked,
    from: Option<IconRect>,
    place: Option<String>,
}

pub(super) async fn follow(hub: Hub) {
    let manager = match UserManager::shared().await {
        Ok(manager) => manager,
        Err(error) => {
            log::warn!("launches get no placeholder: {error}");
            return;
        }
    };
    let changes = match manager.unit_changes().await {
        Ok(changes) => changes,
        Err(error) => {
            log::warn!("launches get no placeholder: {error}");
            return;
        }
    };
    let mut changes = std::pin::pin!(changes);
    let mut starting: HashMap<String, Starting> = HashMap::new();
    while let Some(change) = changes.next().await {
        match change {
            UnitChange::New(unit) => {
                if let Some(launch) = starting_of(&unit) {
                    starting.insert(unit, launch);
                }
            }
            UnitChange::JobEnded { unit, done } => {
                let Some(launch) = starting.remove(&unit) else {
                    continue;
                };
                if done {
                    announce(&hub, manager, unit, launch).await;
                }
            }
            UnitChange::Removed(unit) => {
                starting.remove(&unit);
            }
        }
    }
}

fn starting_of(unit: &str) -> Option<Starting> {
    let noted = app_scope::take_launch(unit).unwrap_or_default();
    let asked = asked_of(noted.intent)?;
    let desktop_id = app_scope::desktop_id_of_unit(unit)?;
    Some(Starting {
        desktop_id,
        asked,
        from: noted.from,
        place: noted.place,
    })
}

async fn announce(hub: &Hub, manager: &UserManager, unit: String, launch: Starting) {
    let at_ms = util::now_ms();
    let Starting {
        desktop_id,
        asked,
        from,
        place,
    } = launch;
    let known_id = desktop_id.clone();
    let installed =
        tokio::task::spawn_blocking(move || desktop::installed_apps().entry(&known_id).is_some())
            .await
            .unwrap_or(false);
    if !installed {
        return;
    }
    let pid = match manager.first_process_of(&unit).await {
        Ok(Some(pid)) => pid,
        Ok(None) => return,
        Err(error) => {
            log::info!("{unit}: no process to follow ({error})");
            return;
        }
    };
    let exit = match util::process_exit(pid) {
        Ok(exit) => exit,
        Err(error) => {
            log::info!("{unit}: process {pid} can't be followed ({error})");
            return;
        }
    };
    log::info!("{desktop_id} started in {unit}");
    let started = Started {
        token: util::random_hex(),
        desktop_id,
        pid: Some(pid),
        unit: Some(unit),
        asked,
        at_ms,
        from,
        place,
    };
    tell_started(hub, &started, async move {
        let _exited = exit.readable().await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::app_scope::{Intent, UnitLaunch};

    fn intended(intent: Intent) -> UnitLaunch {
        UnitLaunch {
            intent: Some(intent),
            from: None,
            place: None,
        }
    }

    #[test]
    fn a_scope_spawn_started_in_the_background_is_no_launch() {
        let unit = app_scope::fresh_unit_name("steam");
        app_scope::set_launch(&unit, intended(Intent::NoWindow));
        assert_eq!(starting_of(&unit), None);
        assert_eq!(
            starting_of(&unit).map(|launch| launch.asked),
            Some(Asked::AnyWindow),
            "the intent is taken once"
        );
    }

    #[test]
    fn a_new_window_action_is_carried_and_a_scope_without_an_intent_asks_for_any_window() {
        let unit = app_scope::fresh_unit_name("zen");
        app_scope::set_launch(&unit, intended(Intent::NewWindow));
        assert_eq!(
            starting_of(&unit),
            Some(Starting {
                desktop_id: "zen.desktop".into(),
                asked: Asked::NewWindow,
                from: None,
                place: None,
            })
        );
        let elsewhere = "app-glib-zen-1234.scope";
        assert_eq!(
            starting_of(elsewhere).map(|launch| launch.asked),
            Some(Asked::AnyWindow)
        );
    }

    #[test]
    fn the_icon_and_the_place_of_a_launch_are_carried_with_any_window_asked() {
        let place = "left 9,9,947,1062 1";
        let unit = app_scope::fresh_unit_name("zen");
        let icon = IconRect {
            x: 900,
            y: 1030,
            w: 48,
            h: 48,
        };
        app_scope::set_launch(
            &unit,
            UnitLaunch {
                intent: None,
                from: Some(icon),
                place: Some(place.into()),
            },
        );
        assert_eq!(
            starting_of(&unit),
            Some(Starting {
                desktop_id: "zen.desktop".into(),
                asked: Asked::AnyWindow,
                from: Some(icon),
                place: Some(place.into()),
            })
        );
    }

    #[test]
    fn an_intent_on_a_unit_that_names_no_entry_is_still_taken() {
        let unit = "app-com.mitchellh.ghostty.service";
        app_scope::set_launch(unit, intended(Intent::NewWindow));
        assert_eq!(starting_of(unit), None);
        assert_eq!(app_scope::take_launch(unit), None);
    }
}
