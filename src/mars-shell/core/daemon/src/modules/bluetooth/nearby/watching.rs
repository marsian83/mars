use serde_json::{Value, json};
use tokio::sync::mpsc::{self, UnboundedReceiver};
use tokio::sync::oneshot;
use tokio::time::Instant;
use zbus::Connection;

use super::super::products::{
    self, Catalogue, NameMatches, Pictures, Recogniser, Remembered, Twins, Wanted,
};
use super::super::view::{self, BLUEZ, Read};
use super::card::{Cards, Then};
use super::monitor::{self, APP_ROOT, MANAGER, MONITOR_PATH, Monitor, Sighting};
use super::{SWITCHED, TOPIC};
use crate::mailbox::{Cmd, CmdError};
use crate::module::Ctx;
use crate::modules::activity;
use crate::util::objmgr::{self, Objects};
use crate::util::sleep_until;

type PairingReply = oneshot::Receiver<Result<Value, CmdError>>;

const COULDNT_CONNECT: &str = "Couldn't connect";

pub(super) struct Watching<'c> {
    ctx: &'c Ctx,
    conn: Connection,
    objs: Option<Objects>,
    sightings: UnboundedReceiver<Sighting>,
    registered_on: Option<String>,
    told_no_monitor: bool,
    catalogue: &'static Catalogue,
    remembered: Remembered,
    names: NameMatches,
    twins: Twins,
    pictures: Pictures,
    cards: Cards,
    pairing: Option<PairingReply>,
}

impl<'c> Watching<'c> {
    pub(super) async fn start(ctx: &'c Ctx) -> anyhow::Result<Watching<'c>> {
        let conn = objmgr::system_bus().await?;
        let (sightings_tx, sightings) = mpsc::unbounded_channel();
        if ctx.opts.may_act(ctx.id) {
            let server = conn.object_server();
            server.at(APP_ROOT, zbus::fdo::ObjectManager).await?;
            let watcher = Monitor {
                sightings: sightings_tx,
                conn: conn.clone(),
            };
            server.at(MONITOR_PATH, watcher).await?;
        }
        let (remembered, pictures) = tokio::task::spawn_blocking(|| {
            let remembered = Remembered::read(&products::remembered_file());
            (remembered, Pictures::shipped_with_mars())
        })
        .await?;
        Ok(Watching {
            ctx,
            conn,
            objs: None,
            sightings,
            registered_on: None,
            told_no_monitor: false,
            catalogue: products::shipped_catalogue().await,
            remembered,
            names: NameMatches::default(),
            twins: Twins::default(),
            pictures,
            cards: Cards::default(),
            pairing: None,
        })
    }

    pub(super) async fn until_switched_off(mut self) -> anyhow::Result<()> {
        let watched = self.watch().await;
        let stopped = self.stop().await;
        watched.and(stopped)
    }

    async fn watch(&mut self) -> anyhow::Result<()> {
        let mut updates = objmgr::mirror(self.conn.clone(), BLUEZ).await?;
        loop {
            tokio::select! {
                update = updates.recv() => {
                    let Some(objs) = update else { anyhow::bail!("the system bus went away") };
                    if objs.is_none() {
                        self.cards.bluez_gone();
                    }
                    self.objs = objs;
                    self.register_monitor().await;
                    self.refresh();
                }
                Some(sighting) = self.sightings.recv() => {
                    self.cards.sighted(sighting);
                    self.refresh();
                }
                cmd = self.ctx.cmd() => {
                    if self.answer(cmd) {
                        return Ok(());
                    }
                }
                reply = pairing_reply(&mut self.pairing) => self.paired(reply),
                Some(()) = self.pictures.changed() => self.publish(),
                () = sleep_until(self.cards.next_expiry()) => {
                    match self.cards.expire(Instant::now()) {
                        Some(Then::Pair(target)) => self.pair(&target),
                        Some(Then::StopPairing(target)) => self.stop_pairing(&target),
                        None => {}
                    }
                    self.publish();
                }
            }
        }
    }

    fn read(&mut self) -> Read {
        let mut read = view::read(self.objs.as_ref());
        Recogniser {
            catalogue: self.catalogue,
            remembered: &self.remembered,
            names: &mut self.names,
            twins: &mut self.twins,
        }
        .recognise(&mut read.devices);
        read
    }

    fn refresh(&mut self) {
        let read = self.read();
        let now = Instant::now();
        self.count_close_from_the_mirror(&read, now);
        let had_card = self.cards.current.is_some();
        self.cards.offer(&read);
        if !had_card && let Some(card) = &self.cards.current {
            self.pictures
                .seen_again(self.catalogue.art(card.product, card.colour));
        }
        if let Some(target) = self.cards.follow(&read, now) {
            self.pair(&target);
        }
        self.publish();
    }

    fn count_close_from_the_mirror(&mut self, read: &Read, now: Instant) {
        if self.registered_on.is_none() {
            return;
        }
        for advert in self.cards.close_from_the_mirror(read, now) {
            log::warn!(
                "bluetooth-nearby: BlueZ shows {advert} close, but bluetoothd reported no DeviceFound for it: its advertisement monitors may have stopped (a controller error does that)"
            );
        }
    }

    fn publish(&mut self) {
        if let Some(card) = &self.cards.current {
            let art = self.catalogue.art(card.product, card.colour);
            let now = Instant::now();
            self.pictures.want(art, Wanted::StillAndIntro, now);
            let arriving = self.pictures.arriving(art);
            self.cards.hold_for_picture(arriving, now);
        }
        let state = self.cards.state(self.catalogue, &self.pictures);
        self.ctx.state(TOPIC, state);
    }

    fn answer(&mut self, cmd: Cmd) -> bool {
        match cmd.verb.as_str() {
            "bluetooth-nearby.connect" => {
                let read = self.read();
                if let Some(target) = self.cards.connect(&read, Instant::now()) {
                    self.pair(&target);
                }
                cmd.reply.ok(json!({}));
            }
            "bluetooth-nearby.dismiss" => {
                if let Some(target) = self.cards.dismiss() {
                    self.stop_pairing(&target);
                }
                cmd.reply.ok(json!({}));
            }
            SWITCHED => {
                cmd.reply.ok(json!({}));
                return activity::module_switched_off(self.ctx.id);
            }
            verb => cmd
                .reply
                .err(CmdError::unknown(format!("no command {verb}"))),
        }
        self.publish();
        false
    }

    fn pair(&mut self, target: &str) {
        if let Err(refused) = self.ctx.acting() {
            log::info!("bluetooth-nearby: {}", refused.msg);
            self.cards
                .pairing_failed(COULDNT_CONNECT.into(), Instant::now());
            return;
        }
        let asked = self
            .ctx
            .hub
            .ask("bluetooth.pair", json!({"device": target}));
        self.pairing = Some(asked);
    }

    fn stop_pairing(&mut self, target: &str) {
        self.pairing = None;
        let cancel = json!({"device": target});
        if !self
            .ctx
            .hub
            .tell("bluetooth", "bluetooth.cancel_pair", cancel)
        {
            log::debug!("bluetooth-nearby: no bluetooth module to stop pairing");
        }
    }

    fn paired(&mut self, reply: Result<Value, CmdError>) {
        self.pairing = None;
        match reply {
            Ok(answer) if answer.get("paired").and_then(Value::as_bool) == Some(true) => {}
            Ok(answer) => match answer.get("error").and_then(Value::as_str) {
                Some(words) => self.cards.pairing_failed(words.to_string(), Instant::now()),
                None => {
                    self.cards.dismiss();
                }
            },
            Err(refused) => {
                log::info!("bluetooth-nearby: pairing refused: {}", refused.msg);
                self.cards
                    .pairing_failed(COULDNT_CONNECT.into(), Instant::now());
            }
        }
        self.refresh();
    }

    async fn register_monitor(&mut self) {
        let Some(objs) = &self.objs else {
            self.registered_on = None;
            return;
        };
        if !self.ctx.opts.may_act(self.ctx.id) {
            return;
        }
        let adapter = objs
            .iter()
            .find(|(_, ifaces)| ifaces.contains_key(MANAGER))
            .map(|(path, _)| path.clone());
        let Some(adapter) = adapter else {
            self.registered_on = None;
            if !self.told_no_monitor && objs.values().any(|i| i.contains_key(view::ADAPTER)) {
                log::info!(
                    "bluetooth-nearby: bluetoothd offers no advertisement monitor (it runs without --experimental), so no nearby cards"
                );
                self.told_no_monitor = true;
            }
            return;
        };
        if self.registered_on.as_deref() == Some(adapter.as_str()) {
            return;
        }
        match monitor::register(&self.conn, &adapter).await {
            Ok(()) => self.registered_on = Some(adapter),
            Err(error) if error.short_name() == "AlreadyExists" => {
                self.registered_on = Some(adapter);
            }
            Err(error) => log::warn!("bluetooth-nearby: watching for nearby devices: {error}"),
        }
    }

    async fn stop(&mut self) -> anyhow::Result<()> {
        self.ctx.state(TOPIC, json!({"on": false}));
        if let Some(adapter) = self.registered_on.take()
            && let Err(error) = monitor::unregister(&self.conn, &adapter).await
        {
            log::info!("bluetooth-nearby: no longer watching: {error}");
        }
        if self.ctx.opts.may_act(self.ctx.id) {
            let server = self.conn.object_server();
            server.remove::<Monitor, _>(MONITOR_PATH).await?;
            server
                .remove::<zbus::fdo::ObjectManager, _>(APP_ROOT)
                .await?;
        }
        Ok(())
    }
}

async fn pairing_reply(pairing: &mut Option<PairingReply>) -> Result<Value, CmdError> {
    match pairing {
        Some(reply) => reply
            .await
            .unwrap_or_else(|_| Err(CmdError::unavailable("Bluetooth restarted".into()))),
        None => std::future::pending().await,
    }
}
