use std::time::Duration;

use super::super::model;
use super::super::tunnel::Started;
use super::ICON;
use super::ICON_DISCONNECTED;
use super::Job;
use super::Keeper;
use super::Network;
use super::Routes;
use super::Seen;
use super::Urgency;
use super::limits::GRACE;
use super::limits::RETRY_AT_LEAST;
use super::limits::RETRY_MIN;
use super::limits::SETTLED_MARGIN;
use super::limits::TICK_ON;
use super::limits::TICK_VERIFY;
use super::limits::TICK_WHILE_AN_APP_IS_ON;
use super::seen::intention;
use super::seen::restarted;
use super::seen::text;
use crate::util::py;

impl Keeper {
    pub(super) fn start(&mut self, w: &mut dyn Network) {
        let files = w.files();
        w.switch_lan(files.lan_on());
        self.up = files.tunnel().map(|t| t.name.clone());
        if let Some(intended) = text(&files.state, "profile") {
            if self.up.is_none() && files.app_tunnel().is_none() {
                let started = if py::truthy_opt(files.state.get("auto_on")) {
                    Started::ForUntrustedNetwork
                } else {
                    Started::ByHand
                };
                if let Err(e) = w.connect(intended, started) {
                    w.log(&format!("reconnecting {intended}: {e}"));
                }
                self.up = w.files().tunnel().map(|t| t.name.clone());
            }
        } else {
            let ssid = self.ssid.clone();
            self.on_network(w, ssid.as_deref());
        }
        self.exit_lookup_wanted = true;
        self.check(w);
    }

    pub(super) fn network(&mut self, w: &mut dyn Network) {
        let Some(ssid) = w.current_wifi() else { return };
        if self.ssid.as_deref() == Some(ssid.as_str()) {
            return;
        }
        self.ssid = Some(ssid.clone());
        self.on_network(w, Some(&ssid));
        self.exit_lookup_wanted = true;
        self.check(w);
    }

    pub(super) fn on_network(&mut self, w: &mut dyn Network, ssid: Option<&str>) {
        let files = w.files();
        let state = &files.state;
        let Some(ssid) = ssid.filter(|s| !s.is_empty() && files.auto_on()) else {
            return;
        };
        let trusted = model::trusted(&files).iter().any(|t| t == ssid);
        let intended = text(state, "profile");
        if !trusted && intended.is_none() {
            if let Some(app) = files.app_tunnel() {
                w.log(&format!("{ssid} isn't trusted, but {} is on", app.title()));
                return;
            }
            let profiles = files.profiles();
            let Some(key) = files.auto_target(&profiles) else {
                return;
            };
            w.log(&format!("{ssid} isn't trusted; connecting to {key}"));
            let outcome = w.connect_to(&key, Started::ForUntrustedNetwork);
            self.up = w.files().tunnel().map(|t| t.name.clone());
            if let Err(e) = outcome {
                let body = format!("{ssid} isn't trusted, but: {e}");
                w.notify(
                    "VPN didn't turn on",
                    &body,
                    ICON_DISCONNECTED,
                    Urgency::Critical,
                );
            } else {
                let title = model::key_title(&profiles, Some(&key)).unwrap_or_default();
                let body = format!("{ssid} isn't a trusted network · {title}");
                w.notify("VPN on", &body, ICON, Urgency::Normal);
            }
        } else if let (true, Some(intended)) = (trusted, intended)
            && py::truthy_opt(state.get("auto_on"))
        {
            w.log(&format!(
                "{ssid} is trusted and {intended} was turned on for an untrusted network; disconnecting"
            ));
            if let Err(e) = w.disconnect() {
                w.log(&format!("disconnecting: {e}"));
            }
            self.up = None;
            let body = format!("{ssid} is trusted");
            w.notify("VPN off", &body, ICON_DISCONNECTED, Urgency::Normal);
        }
    }

    pub(super) fn check(&mut self, w: &mut dyn Network) {
        let mono = w.mono();
        let files = w.files();
        let profiles = files.profiles();
        let seen = Seen {
            state: &files.state,
            profiles: &profiles,
            now: w.now(),
        };
        let name = files.tunnel().map(|t| t.name.clone());
        let intended = intention(w, &seen, name.as_deref());
        if name != self.up {
            self.tunnel_changed(w, name.as_deref(), &profiles);
        }
        let app = files.app_tunnel().map(|t| t.interface.to_string());
        if app != self.app_up {
            self.app_up = app;
            self.exit_lookup_wanted = true;
        }
        match (intended.as_deref(), name.as_deref()) {
            (Some(_), None) if seen.settling() => {
                let settled_in = GRACE.as_secs_f64() - seen.since_changed();
                let wait = Duration::from_secs_f64(settled_in.max(0.0)) + SETTLED_MARGIN;
                self.later(Job::Check, mono, wait);
            }
            (Some(_), None) if self.app_up.is_some() => {
                self.later(Job::Check, mono, TICK_WHILE_AN_APP_IS_ON);
            }
            (Some(intended), None) => {
                self.on_dropped(w, intended, &seen);
                let wait = (self.retry_at - seen.now).max(RETRY_AT_LEAST.as_secs_f64());
                self.later(Job::Check, mono, Duration::from_secs_f64(wait));
            }
            (Some(_), Some(name)) => {
                if self.routes != Routes::Settled {
                    self.check_routes(w, name, &seen);
                }
                let tick = if self.check_stall(w, name, &seen) {
                    TICK_ON
                } else {
                    TICK_VERIFY
                };
                self.later(Job::Check, mono, tick);
            }
            (None, _) => {
                self.dropped_at = None;
                if !seen.settling() && w.files().killswitch.is_some() {
                    w.lower_killswitches();
                }
            }
        }
    }

    pub(super) fn tunnel_changed(
        &mut self,
        w: &mut dyn Network,
        name: Option<&str>,
        profiles: &[model::Profile],
    ) {
        self.up = name.map(String::from);
        self.counters = None;
        self.silent_told = false;
        if let Some(name) = name {
            if self.dropped_at.is_some() {
                let back = model::describe(profiles, Some(name));
                w.notify("VPN back", &back, ICON, Urgency::Normal);
            }
            self.dropped_at = None;
            self.backoff = RETRY_MIN;
            self.retry_at = 0.0;
        }
        self.exit_lookup_wanted = true;
    }

    pub(super) fn on_dropped(&mut self, w: &mut dyn Network, intended: &str, seen: &Seen) {
        let now = seen.now;
        let killswitch = py::truthy_opt(seen.state.get("killswitch"));
        let place = model::describe(seen.profiles, Some(intended));
        if self.dropped_at.is_none() {
            self.dropped_at = Some(now);
            let body = if killswitch {
                format!("Internet is blocked until {place} is back. Reconnecting…")
            } else {
                format!("You're not protected until {place} is back. Reconnecting…")
            };
            w.notify(
                "VPN disconnected",
                &body,
                ICON_DISCONNECTED,
                Urgency::Critical,
            );
        }
        if killswitch && w.files().killswitch.as_deref() != Some(intended) {
            w.raise_killswitch(intended);
        }
        if now < self.retry_at {
            return;
        }
        if restarted(w, intended) {
            w.save_state(vec![("up_since", now.into())]);
            if killswitch {
                w.raise_killswitch(intended);
            }
        }
        self.retry_later(now);
    }
}
