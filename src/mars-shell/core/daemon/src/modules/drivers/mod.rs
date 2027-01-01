mod attached;
mod back_notice;
mod card;
mod catalog;
mod catalog_devices;
mod choice;
mod configured_repos;
mod devices;
mod facts;
mod file_stamp;
mod firmware_gaps;
mod graphics;
mod installed;
mod kernel_lines;
mod kernel_packages;
mod listed_only;
mod machine;
mod makers;
mod microcode;
mod module_drivers;
mod notice;
mod nvidia;
mod nvidia_card;
mod offer_notes;
mod out_of_tree;
mod page;
mod pci_function;
mod places;
mod repo_packages;
mod report;
mod settling;
#[cfg(test)]
mod tests;
mod trial_file;
mod trial_units;
mod watches;

use std::collections::HashSet;
use std::future;
use std::time::Duration;

use mars_core_proto::Kind;
use serde_json::{Value, json};
use tokio::task::{JoinError, JoinHandle};

use crate::args;
use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::util::finished;
use crate::util::jobs::StopOnDrop;
use crate::util::online::OnlineWatch;
use back_notice::{BackChange, BackNotice};
use facts::{Facts, Kept};
use graphics::Sleeper;
use offer_notes::OfferNotes;
use places::Places;
use trial_file::{Trial, TrialStage, TrialState};
use watches::{Watched, Watches};

const PAGE: &str = "drivers";
const TRIAL_TOPIC: &str = "drivers.trial";
const SLEEP_CHECK: Duration = Duration::from_secs(5);
const SETTINGS_PAGE: &str = "drivers";

pub struct Drivers;

impl Module for Drivers {
    fn id(&self) -> &'static str {
        "drivers"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            (PAGE.into(), Kind::State),
            (TRIAL_TOPIC.into(), Kind::State),
        ]
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let places = Places::from_env();
            let mut watches = Watches::open(&places)?;
            let mut followed = ctx
                .hub
                .subscribed(PAGE)
                .expect("the module declares its topics before it runs");
            let mut trial = TrialNotice::default();
            trial.publish(&ctx, &places).await;
            let mut page_state = Page::default();
            page_state.follow(*followed.borrow_and_update());
            let mut offer_notes = OfferNotes::default();
            loop {
                tokio::select! {
                    changed = followed.changed() => {
                        changed?;
                        page_state.follow(*followed.borrow_and_update());
                    }
                    watched = watches.next() => {
                        let watched = watched?;
                        if matches!(watched, Watched::Trial | Watched::Devices) {
                            trial.publish(&ctx, &places).await;
                        }
                        page_state.read_again();
                        offer_notes.want_after(watched);
                    }
                    () = sleep_changed(page_state.sleeper.as_ref()) => page_state.read_again(),
                    online = page_state.online_watch.changed() => {
                        page_state.online_now(online);
                    }
                    () = future::ready(()), if page_state.due && page_state.reading.is_none() => {
                        page_state.start_reading(&places);
                    }
                    read = finished(page_state.reading.as_mut()) => page_state.read(&ctx, read),
                    () = future::ready(()), if offer_notes.ready_to_look() => {
                        offer_notes.start_looking(&ctx, &places, page_state.kept.clone());
                    }
                    looked = finished(offer_notes.looking.as_mut()) => {
                        if let Some(kept) = offer_notes.looked(looked) {
                            page_state.kept = kept;
                        }
                    }
                    cmd = ctx.cmd() => answer(&ctx, &places, cmd),
                }
            }
        })
    }
}

struct Page {
    followed: bool,
    kept: Kept,
    online: bool,
    online_watch: OnlineWatch,
    missing_firmware: Option<HashSet<String>>,
    reading: Option<JoinHandle<(Facts, Option<Sleeper>)>>,
    sleeper: Option<Sleeper>,
    due: bool,
}

impl Default for Page {
    fn default() -> Page {
        Page {
            followed: false,
            kept: Kept::default(),
            online: true,
            online_watch: OnlineWatch::default(),
            missing_firmware: None,
            reading: None,
            sleeper: None,
            due: false,
        }
    }
}

impl Page {
    fn follow(&mut self, followed: bool) {
        self.followed = followed;
        self.missing_firmware = None;
        self.sleeper = None;
        self.due = followed;
        if followed {
            self.online_watch.start();
        } else {
            self.online_watch.stop();
        }
    }

    fn read_again(&mut self) {
        self.due = self.followed;
    }

    fn online_now(&mut self, online: bool) {
        if self.followed && online != self.online {
            self.online = online;
            self.read_again();
        }
    }

    fn start_reading(&mut self, places: &Places) {
        self.due = false;
        let places = places.clone();
        let online = self.online;
        let firmware = self.missing_firmware.clone();
        let kept = self.kept.clone();
        self.reading = Some(tokio::task::spawn_blocking(move || {
            let firmware = firmware.unwrap_or_else(firmware_gaps::devices_missing_firmware);
            let facts = Facts::read(&places, online, firmware, kept);
            let sleeper = facts.graphics.sleeper(&places, &facts.machine);
            (facts, sleeper)
        }));
    }

    fn read(&mut self, ctx: &Ctx, read: Result<(Facts, Option<Sleeper>), JoinError>) {
        self.reading = None;
        let (facts, sleeper) = match read {
            Ok(read) => read,
            Err(error) => return log::warn!("drivers: reading the machine: {error}"),
        };
        if !self.followed {
            return;
        }
        self.missing_firmware = Some(facts.missing_firmware.clone());
        self.kept = facts.kept();
        self.sleeper = sleeper;
        ctx.state(PAGE, page::page(&facts));
    }
}

#[derive(Debug, PartialEq)]
enum NoticeChange {
    Post(Value),
    Withdraw,
}

#[derive(Default)]
struct TrialNotice {
    posted_for: Option<(i64, TrialStage)>,
    back: BackNotice,
    back_post: StopOnDrop,
}

impl TrialNotice {
    async fn publish(&mut self, ctx: &Ctx, places: &Places) {
        let reading = places.clone();
        let read = tokio::task::spawn_blocking(move || trial_with_stage(&reading)).await;
        let (state, stage) = match read {
            Ok(read) => read,
            Err(error) => return log::warn!("drivers: reading the trial: {error}"),
        };
        ctx.state(TRIAL_TOPIC, state.to_json(stage));
        match self.back.change(state.off.as_ref()) {
            Some(BackChange::Tell { at, note }) if ctx.acting().is_ok() => {
                let telling = back_notice::tell_once(ctx.hub.clone(), places.clone(), at, note);
                self.back_post = StopOnDrop::default();
                self.back_post.owns(ctx.spawn(telling).abort_handle());
            }
            Some(BackChange::Withdraw) => {
                self.back_post = StopOnDrop::default();
                ctx.hub.tell(
                    "notify",
                    "notify.withdraw",
                    json!({"key": notice::BACK_KEY}),
                );
            }
            Some(BackChange::Tell { .. }) | None => {}
        }
        let posted_before = self.posted_for;
        match self.change(state.trial.as_ref(), stage) {
            Some(NoticeChange::Post(note)) if ctx.acting().is_ok() => {
                if !ctx.hub.tell("notify", "notify.post", note) {
                    log::info!("drivers: a trial waits, and notify didn't take the note");
                    self.posted_for = posted_before;
                }
            }
            Some(NoticeChange::Withdraw) => {
                ctx.hub
                    .tell("notify", "notify.withdraw", json!({"key": notice::KEY}));
            }
            Some(NoticeChange::Post(_)) | None => {}
        }
    }

    fn change(&mut self, trial: Option<&Trial>, stage: Option<TrialStage>) -> Option<NoticeChange> {
        let asking = trial
            .zip(stage)
            .and_then(|(trial, stage)| Some(((trial.started, stage), notice::trial_note(stage)?)));
        let Some((asked_for, note)) = asking else {
            return self.posted_for.take().map(|_| NoticeChange::Withdraw);
        };
        if self.posted_for.replace(asked_for) == Some(asked_for) {
            return None;
        }
        Some(NoticeChange::Post(note))
    }
}

fn trial_with_stage(places: &Places) -> (TrialState, Option<TrialStage>) {
    let state = TrialState::read(&places.state_folder());
    let stage = state.stage(|address| pci_function::driver_of(&places.system("/"), address));
    (state, stage)
}

fn answer(ctx: &Ctx, places: &Places, cmd: Cmd) {
    match cmd.verb.as_str() {
        "drivers.plan" => plan(ctx, places, cmd),
        "drivers.keep" => act(ctx, cmd, trial_units::keep(places.clone())),
        "drivers.again" => act(ctx, cmd, trial_units::try_again(places.clone())),
        "drivers.report" => {
            let report = report::answer(places.clone());
            ctx.spawn(async move { cmd.reply.send(report.await) });
        }
        notice::ANSWERED => note_answered(ctx, places, cmd),
        _ => {
            let error = CmdError::unknown(format!("no command {}", cmd.verb));
            cmd.reply.err(error);
        }
    }
}

fn plan(ctx: &Ctx, places: &Places, cmd: Cmd) {
    let wanted = match WantedChoice::of(&cmd.args) {
        Ok(wanted) => wanted,
        Err(error) => return cmd.reply.err(error),
    };
    let places = places.clone();
    let hub = ctx.hub.clone();
    ctx.spawn(async move {
        let chosen = tokio::task::spawn_blocking(move || {
            let facts = Facts::read(&places, true, HashSet::new(), Kept::default());
            page::chosen(&facts, &wanted.device, &wanted.choice)
        })
        .await;
        let request = match chosen {
            Ok(Some(choice)) => plan_request(&choice),
            Ok(None) => Err(CmdError::not_found("no such device or choice".to_string())),
            Err(error) => Err(CmdError::new("failed", error.to_string())),
        };
        match request {
            Ok(args) => hub.forward(
                "store",
                Cmd {
                    verb: "store.plan".to_string(),
                    args,
                    ..cmd
                },
            ),
            Err(error) => cmd.reply.err(error),
        }
    });
}

struct WantedChoice {
    device: String,
    choice: String,
}

impl WantedChoice {
    fn of(request: &Value) -> Result<WantedChoice, CmdError> {
        Ok(WantedChoice {
            device: args::filled_text(request, "device")?.to_string(),
            choice: args::filled_text(request, "choice")?.to_string(),
        })
    }
}

fn plan_request(choice: &choice::Choice) -> Result<Value, CmdError> {
    if let Some(why) = choice.unavailable {
        return Err(CmdError::new("refused", why.to_string()));
    }
    let Some(change) = &choice.change else {
        return Err(CmdError::bad_request(format!(
            "{} needs no change",
            choice.label
        )));
    };
    Ok(change.plan_request(&choice.title))
}

fn act(
    ctx: &Ctx,
    cmd: Cmd,
    action: impl Future<Output = Result<Value, CmdError>> + Send + 'static,
) {
    if let Err(error) = ctx.acting() {
        return cmd.reply.err(error);
    }
    ctx.spawn(async move {
        cmd.reply.send(action.await);
    });
}

fn note_answered(ctx: &Ctx, places: &Places, cmd: Cmd) {
    match notice::answer(&cmd.args) {
        Some(notice::KEEP) => act(ctx, cmd, trial_units::keep(places.clone())),
        Some(notice::GO_BACK | notice::BODY_CLICK | notice::OPEN) => {
            ctx.hub
                .tell("settings", "settings.open", json!({"page": SETTINGS_PAGE}));
            cmd.reply.send(Ok(json!({})));
        }
        _ => cmd.reply.err(CmdError::bad_request(
            "key: keep, back, default or open".to_string(),
        )),
    }
}

async fn sleep_changed(sleeper: Option<&Sleeper>) {
    let Some(sleeper) = sleeper else {
        return future::pending().await;
    };
    loop {
        tokio::time::sleep(SLEEP_CHECK).await;
        if sleeper.has_changed() {
            return;
        }
    }
}
