use std::sync::mpsc::Sender;
use std::time::Duration;

use tokio::sync::mpsc;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::UnboundedSender;
use tokio::time;
use tokio::time::Interval;
use tokio::time::MissedTickBehavior;
use zbus::Connection;
use zeroize::Zeroizing;

use super::WifiCommand;
use super::WifiNews;
use super::agent::Agent;
use super::agent::Ask;
use super::bus;
use super::bus::Fault;
use super::listing;
use super::listing::Found;
use super::listing::Station;
use super::outcome;
use super::outcome::JoinResult;
use crate::event::Event;

const LIST_EVERY: Duration = Duration::from_secs(5);
const JOIN_WITHIN: Duration = Duration::from_mins(1);

pub(super) async fn run(commands: UnboundedReceiver<WifiCommand>, events: Sender<Event>) {
    let (agent, asks) = mpsc::unbounded_channel();
    let mut ticks = time::interval(LIST_EVERY);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let worker = Worker {
        bus: None,
        agent,
        asks,
        commands,
        events,
        ticks,
        watching: false,
    };
    worker.serve().await;
}

struct Worker {
    bus: Option<Connection>,
    agent: UnboundedSender<Ask>,
    asks: UnboundedReceiver<Ask>,
    commands: UnboundedReceiver<WifiCommand>,
    events: Sender<Event>,
    ticks: Interval,
    watching: bool,
}

struct Sight {
    bus: Connection,
    station: Station,
    found: Vec<Found>,
}

impl Sight {
    async fn leave(&self) {
        bus::disconnect(&self.bus, &self.station.path).await.ok();
    }
}

impl Worker {
    async fn serve(mut self) {
        loop {
            tokio::select! {
                command = self.commands.recv() => match command {
                    Some(command) => self.obey(command).await,
                    None => return,
                },
                Some(ask) = self.asks.recv() => refuse(ask),
                _ = self.ticks.tick(), if self.watching => self.list().await,
            }
        }
    }

    async fn obey(&mut self, command: WifiCommand) {
        match command {
            WifiCommand::Watch(on) => self.watch(on),
            WifiCommand::Join { ssid, password } => {
                let result = self.join(&ssid, password).await;
                self.tell(WifiNews::Joined(result));
                self.ticks.reset_immediately();
            }
            WifiCommand::Stop => {}
        }
    }

    fn watch(&mut self, on: bool) {
        self.watching = on;
        self.ticks.reset_immediately();
    }

    fn tell(&self, news: WifiNews) {
        self.events.send(Event::Wifi(news)).ok();
    }

    async fn list(&mut self) {
        let sight = match self.look().await {
            Ok(Some(sight)) => sight,
            Ok(None) => return self.tell(WifiNews::NoDevice),
            Err(_) => return self.tell(WifiNews::NoAnswer),
        };
        let station = &sight.station;
        if sight.found.is_empty() && station.scanning {
            return;
        }
        let networks = sight.found.into_iter().map(|found| found.network).collect();
        self.tell(WifiNews::Listed(networks));
        if !station.scanning && station.connected.is_none() {
            bus::scan(&sight.bus, &station.path).await.ok();
        }
    }

    async fn look(&mut self) -> Result<Option<Sight>, Fault> {
        let looked = self.try_look().await;
        if let Err(Fault::Lost) = looked {
            self.bus = None;
        }
        looked
    }

    async fn try_look(&mut self) -> Result<Option<Sight>, Fault> {
        let bus = self.connection().await?;
        let objects = bus::objects(&bus).await?;
        for device in listing::unpowered(&objects) {
            bus::power_on(&bus, &device).await.ok();
        }
        let Some(station) = listing::station_of(&objects) else {
            return Ok(None);
        };
        let ordered = bus::ordered_networks(&bus, &station.path).await?;
        let found = listing::found_of(listing::seen_of(&objects, &station, ordered));
        Ok(Some(Sight {
            bus,
            station,
            found,
        }))
    }

    async fn connection(&mut self) -> Result<Connection, Fault> {
        if let Some(bus) = &self.bus {
            return Ok(bus.clone());
        }
        let agent = Agent {
            asks: self.agent.clone(),
        };
        let bus = bus::open(agent).await?;
        self.bus = Some(bus.clone());
        Ok(bus)
    }

    async fn join(&mut self, ssid: &str, password: Zeroizing<String>) -> JoinResult {
        self.try_join(ssid, password)
            .await
            .unwrap_or_else(|fault| outcome::join_result(&Err(fault), false))
    }

    async fn try_join(
        &mut self,
        ssid: &str,
        password: Zeroizing<String>,
    ) -> Result<JoinResult, Fault> {
        let Some(sight) = self.look().await? else {
            return Ok(JoinResult::NotFound);
        };
        let Some(network) = sight
            .found
            .iter()
            .find(|found| found.network.ssid == ssid)
            .map(|found| found.path.clone())
        else {
            return Ok(JoinResult::NotFound);
        };
        bus::register_agent(&sight.bus).await?;
        let password = (!password.is_empty()).then_some(password);
        Ok(self.connect(&sight, &network, password).await)
    }

    async fn connect(
        &mut self,
        sight: &Sight,
        network: &str,
        mut password: Option<Zeroizing<String>>,
    ) -> JoinResult {
        let connecting = bus::connect(&sight.bus, network, JOIN_WITHIN);
        tokio::pin!(connecting);
        let mut gave_password = false;
        loop {
            tokio::select! {
                biased;
                connected = &mut connecting => {
                    if matches!(connected, Err(Fault::TimedOut)) {
                        sight.leave().await;
                    }
                    return outcome::join_result(&connected, gave_password);
                }
                Some(ask) = self.asks.recv() => {
                    gave_password |= answer(ask, network, &mut password);
                }
                command = self.commands.recv() => {
                    if self.stops(command.as_ref()) {
                        sight.leave().await;
                        return JoinResult::Stopped;
                    }
                }
            }
        }
    }

    fn stops(&mut self, command: Option<&WifiCommand>) -> bool {
        match command {
            Some(WifiCommand::Watch(on)) => {
                self.watch(*on);
                false
            }
            Some(WifiCommand::Join { .. }) => false,
            Some(WifiCommand::Stop) | None => true,
        }
    }
}

fn answer(ask: Ask, network: &str, password: &mut Option<Zeroizing<String>>) -> bool {
    let given = if ask.network.as_str() == network {
        password.take()
    } else {
        None
    };
    let gave = given.is_some();
    ask.answer.send(given).ok();
    gave
}

fn refuse(ask: Ask) {
    ask.answer.send(None).ok();
}
