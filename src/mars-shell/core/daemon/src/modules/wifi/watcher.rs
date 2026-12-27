use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Map, Value};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio::time::{self, Instant};

use super::actions::{Acting, Finished};
use super::agent::{AGENT_PATH, Agent, AgentRequest};
use super::doorbell::{self, Doorbell};
use super::host_addresses::LinkAddresses;
use super::panel::{LinkRefresh, Panel};
use super::settings::{self, SettingsPages};
use super::signal::{SIGNAL_AGENT_PATH, SignalLevels};
use super::uplink::{Uplink, UplinkWatch};
use super::{hotspot, hotspot_state, hotspot_state_path, view, watch_hotspot_settings};
use crate::mailbox::{Cmd, CmdError};
use crate::module::Ctx;
use crate::util::inotify::Inotify;
use crate::util::now_s;
use crate::util::objmgr::{self, Objects};
use crate::util::sleep_until;
use mars_fetch::http::{self, Http};

const REWATCH: Duration = Duration::from_secs(30);

pub(super) struct Watcher {
    pub(super) ctx: Ctx,
    pub(super) conn: zbus::Connection,
    pub(super) updates: UnboundedReceiver<objmgr::Update>,
    pub(super) objs: Option<Objects>,
    pub(super) signals: BTreeMap<String, f64>,
    pub(super) diag: Option<Map<String, Value>>,
    pub(super) addresses: LinkAddresses,
    pub(super) http: Arc<dyn Http>,
    pub(super) portal: Option<bool>,
    pub(super) portal_for: Option<String>,
    pub(super) portal_at: Option<Instant>,
    pub(super) portal_answers: UnboundedSender<(String, Option<bool>)>,
    pub(super) portal_heard: UnboundedReceiver<(String, Option<bool>)>,
    pub(super) order: view::Order,
    pub(super) panel: Panel,
    pub(super) levels_asked: bool,
    pub(super) was_scanning: bool,
    pub(super) hotspot: hotspot::HotspotState,
    pub(super) stations: Vec<hotspot::Station>,
    pub(super) bound: Map<String, Value>,
    pub(super) hotspot_asked: Option<hotspot::Asked>,
    pub(super) hotspot_failures_from: f64,
    pub(super) acting: Acting,
    pub(super) finished: UnboundedReceiver<Finished>,
    pub(super) agent_requests: UnboundedReceiver<AgentRequest>,
    pub(super) signal: SignalLevels,
    pub(super) doorbell: Option<Doorbell>,
    pub(super) doorbell_news: UnboundedReceiver<doorbell::News>,
    pub(super) uplink: Uplink,
    pub(super) uplink_watch: UplinkWatch,
    pub(super) settings: SettingsPages,
}

impl Watcher {
    pub(super) async fn new(ctx: Ctx) -> anyhow::Result<Watcher> {
        let conn = objmgr::system_bus().await?;
        let updates = objmgr::mirror(conn.clone(), view::IWD).await?;
        let (agent_tx, agent_requests) = mpsc::unbounded_channel();
        let signal = SignalLevels::new();
        let (doorbell_tx, doorbell_news) = mpsc::unbounded_channel();
        let mut doorbell = None;
        if ctx.opts.may_act(ctx.id) {
            let agent = Agent { requests: agent_tx };
            conn.object_server().at(AGENT_PATH, agent).await?;
            conn.object_server()
                .at(SIGNAL_AGENT_PATH, signal.agent())
                .await?;
            doorbell = Doorbell::connect(&ctx, doorbell_tx)
                .await
                .inspect_err(|error| log::warn!("wifi: no hotspot doorbell: {error}"))
                .ok();
        }
        let (finished_tx, finished) = mpsc::unbounded_channel();
        let (portal_answers, portal_heard) = mpsc::unbounded_channel();
        let uplink_watch = UplinkWatch::follow(&ctx, conn.clone());
        Ok(Watcher {
            ctx,
            conn,
            updates,
            objs: None,
            signals: BTreeMap::new(),
            diag: None,
            addresses: LinkAddresses::default(),
            http: Arc::from(http::from_env()),
            portal: None,
            portal_for: None,
            portal_at: None,
            portal_answers,
            portal_heard,
            order: view::Order::default(),
            panel: Panel::Hidden,
            levels_asked: false,
            was_scanning: false,
            hotspot: hotspot_state(&hotspot_state_path()).await,
            stations: Vec::new(),
            bound: Map::new(),
            hotspot_asked: None,
            hotspot_failures_from: now_s(),
            acting: Acting::new(finished_tx),
            finished,
            agent_requests,
            signal,
            doorbell,
            doorbell_news,
            uplink: Uplink::default(),
            uplink_watch,
            settings: SettingsPages::new(),
        })
    }

    pub(super) async fn run(mut self) -> anyhow::Result<()> {
        let mut shown_rx = self.ctx.shown();
        self.panel = Panel::from_shown(&shown_rx.borrow());
        let state_path = hotspot_state_path();
        let inotify = Inotify::new()?;
        let mut state_folder = hotspot::StateFolder::follow(&inotify);
        watch_hotspot_settings(&inotify);
        let mut link_at: Option<Instant> = None;
        self.ring_doorbell();
        self.publish().await;
        loop {
            tokio::select! {
                update = self.updates.recv() => {
                    let Some(objects) = update else { anyhow::bail!("the system bus went away") };
                    let new_link = self.iwd_changed(objects).await;
                    if self.panel != Panel::Hidden && (new_link || link_at.is_none()) {
                        link_at = Some(Instant::now());
                    }
                }
                events = inotify.events() => {
                    state_folder.heard(&events?);
                    self.reread_hotspot(&state_path).await;
                }
                () = sleep_until(self.hotspot_asked.as_ref().map(hotspot::Asked::deadline)) => {
                    self.reread_hotspot(&state_path).await;
                }
                () = time::sleep(REWATCH), if !state_folder.is_followed() => {
                    if state_folder.follow_again(&inotify) {
                        self.reread_hotspot(&state_path).await;
                    }
                }
                () = sleep_until(link_at) => {
                    link_at = self.panel.link_refresh().map(|every| Instant::now() + every);
                    self.link().await;
                }
                changed = shown_rx.changed() => {
                    changed?;
                    let panel = Panel::from_shown(&shown_rx.borrow());
                    link_at = self.panel_changed(panel).await.next_link(link_at);
                }
                cmd = self.ctx.cmd() => self.answer(cmd).await,
                Some(done) = self.finished.recv() => self.finished(done).await,
                Some((network, captive)) = self.portal_heard.recv() => {
                    self.portal_answered(&network, captive).await;
                }
                Some(request) = self.agent_requests.recv() => self.agent_asks(request).await,
                Some(news) = self.signal.news.recv() => self.signal_heard(news).await,
                Some(news) = self.doorbell_news.recv() => self.doorbell_heard(news).await,
                Some(uplink) = self.uplink_watch.news.recv() => self.uplink_changed(uplink).await,
                Some(heard) = self.settings.reads.join_next() => self.settings_heard(heard),
                Some(done) = self.settings.changes.join_next() => self.settings_changed(done).await,
                Some(done) = self.settings.reveals.join_next() => settings::password_revealed(done),
                () = sleep_until(self.acting.seek_deadline()) => self.seek_ran_out().await,
                () = sleep_until(self.acting.next_expiry()) => {
                    self.acting.expire(Instant::now());
                    self.publish().await;
                }
            }
        }
    }

    pub(super) async fn reread_hotspot(&mut self, state_path: &Path) {
        self.hotspot = hotspot_state(state_path).await;
        self.settle_hotspot_ask(Instant::now());
        self.ring_doorbell();
        self.publish().await;
    }

    async fn iwd_changed(&mut self, objects: Option<Objects>) -> bool {
        let iwd_came = self.objs.is_none() && objects.is_some();
        self.objs = objects;
        self.read_saved_again();
        if iwd_came {
            self.register_agent();
            self.signal.forget_registration();
        }
        self.after_change().await
    }

    pub(super) async fn panel_changed(&mut self, panel: Panel) -> LinkRefresh {
        let before = self.panel;
        self.panel = panel;
        if panel == Panel::Hidden {
            self.cancel_ask();
            self.publish().await;
            return LinkRefresh::Stop;
        }
        let opened_details = panel == Panel::Details && before != Panel::Details;
        if before != Panel::Hidden && !opened_details {
            return LinkRefresh::Keep;
        }
        self.addresses.refresh();
        if before != Panel::Hidden {
            return LinkRefresh::Now;
        }
        self.levels_asked = false;
        self.after_change().await;
        LinkRefresh::Now
    }

    pub(super) async fn answer(&mut self, cmd: Cmd) {
        let verb = cmd.verb.as_str();
        if verb == "topic.open" {
            return self.settings_opened(&cmd.args);
        }
        if verb == "topic.close" {
            return self.settings_closed(&cmd.args);
        }
        if ["hotspot.qr", "hotspot.random_password"].contains(&verb) {
            return self.hotspot_act(cmd).await;
        }
        if verb.starts_with("hotspot.") {
            if let Err(refused) = self.ctx.acting() {
                return cmd.reply.err(refused);
            }
            return self.hotspot_act(cmd).await;
        }
        if verb.starts_with("wifi.") || verb.starts_with("prompt.") {
            return self.act(cmd).await;
        }
        let refusal = CmdError::unknown(format!("no command {verb}"));
        cmd.reply.err(refusal);
    }

    async fn after_change(&mut self) -> bool {
        let s = view::read(self.objs.as_ref(), &self.signals);
        let scan_finished = self.was_scanning && !s.scanning;
        let new_link = self.addresses.follow(&s, Instant::now());
        if new_link {
            self.diag = None;
            self.portal = None;
            self.portal_for = None;
        }
        if self.panel != Panel::Hidden {
            let offline = view::OFFLINE.contains(&s.state.as_str());
            let opening = !self.levels_asked && !offline;
            if opening || scan_finished {
                self.levels_asked = true;
                self.ask_signal_levels(&s).await;
            }
            if opening && self.ctx.opts.may_act(self.ctx.id) {
                self.scan_quietly(&s);
            }
        }
        self.was_scanning = s.scanning;
        self.seek(&s, scan_finished);
        self.follow_signal_of(&s);
        self.publish().await;
        new_link
    }
}
