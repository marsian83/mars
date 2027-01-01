use std::collections::BTreeMap;
use std::mem;
use std::time::Instant;

use jiff::Timestamp;
use mars_install_proto::ClientMsg;
use mars_install_proto::EngineMsg;
use mars_install_proto::ErrorAction;
use mars_install_proto::PROTO;
use mars_install_proto::Phase;
use mars_install_proto::Request;
use mars_install_proto::RequestRefusal;

use super::pages::AccountForm;
use super::pages::ConfirmForm;
use super::pages::DiskForm;
use super::pages::FinishForm;
use super::pages::HelloForm;
use super::pages::LogPick;
use super::pages::LookForm;
use super::pages::PassphraseForm;
use super::pages::RecoveryForm;
use super::pages::RepairForm;
use super::pages::ReviewForm;
use super::pages::UnfinishedForm;
use super::pages::WifiForm;
use super::pending::Asked;
use super::pending::Pending;
use super::pick::PickForm;
use super::step::Step;
use super::step::StepsShown;
use super::step::steps;
use crate::catalog::Catalog;
use crate::catalog::Learned;
use crate::engine_view::EngineView;
use crate::input::Key;
use crate::wifi::WifiCommand;
use crate::wifi::WifiNews;
use crate::words;

pub(crate) const ROLE: &str = "text";

pub(crate) enum Effect {
    Send(ClientMsg),
    Wifi(WifiCommand),
    Quit,
}

pub(crate) struct Flow {
    pub(super) engine: EngineView,
    pub(super) catalog: Catalog,
    pub(super) step: Step,
    pub(super) locked: bool,
    pub(super) placed: bool,
    pub(super) cancel_asked: bool,
    pub(super) next_id: u64,
    pub(super) pending: BTreeMap<u64, Asked>,
    pub(super) effects: Vec<Effect>,
    pub(super) ticks: u64,
    pub(super) wall: Timestamp,
    pub(super) problem: Option<String>,
    pub(super) why: Option<String>,
    pub(super) stopped: Option<String>,
    pub(super) locked_at: Option<Instant>,
    pub(super) done_at: Option<Instant>,
    pub(super) hello: HelloForm,
    pub(super) disk: DiskForm,
    pub(super) confirm: ConfirmForm,
    pub(super) keyboard: PickForm,
    pub(super) account: AccountForm,
    pub(super) passphrase: PassphraseForm,
    pub(super) recovery: RecoveryForm,
    pub(super) wifi: WifiForm,
    pub(super) zone: PickForm,
    pub(super) look: LookForm,
    pub(super) review: ReviewForm,
    pub(super) finish: FinishForm,
    pub(super) unfinished: UnfinishedForm,
    pub(super) repair: RepairForm,
    pub(super) log_pick: LogPick,
}

impl Flow {
    #[must_use]
    pub(crate) fn new(catalog: Catalog, wall: Timestamp) -> Self {
        let hello = HelloForm::default();
        let language = catalog.languages.first().copied();
        let keyboard = PickForm::chosen(language.map_or("us", |language| language.keyboard));
        let zone = PickForm::chosen(
            catalog
                .live_zone
                .as_deref()
                .or(language.map(|language| language.zone))
                .unwrap_or("UTC"),
        );
        let look = LookForm::default();
        Self {
            engine: EngineView::default(),
            catalog,
            step: Step::Hello,
            locked: false,
            placed: false,
            cancel_asked: false,
            next_id: 0,
            pending: BTreeMap::new(),
            effects: Vec::new(),
            ticks: 0,
            wall,
            problem: None,
            why: None,
            stopped: None,
            locked_at: None,
            done_at: None,
            hello,
            disk: DiskForm::default(),
            confirm: ConfirmForm::default(),
            keyboard,
            account: AccountForm::default(),
            passphrase: PassphraseForm::default(),
            recovery: RecoveryForm::default(),
            wifi: WifiForm::default(),
            zone,
            look,
            review: ReviewForm::default(),
            finish: FinishForm::default(),
            unfinished: UnfinishedForm::default(),
            repair: RepairForm::default(),
            log_pick: LogPick::default(),
        }
    }

    pub(crate) fn take_effects(&mut self) -> Vec<Effect> {
        mem::take(&mut self.effects)
    }

    pub(crate) fn connected(&mut self) {
        self.engine.connected = true;
        if self.stopped.is_some() {
            return;
        }
        self.send(
            Request::Hello {
                proto: PROTO,
                role: ROLE.to_owned(),
            },
            Pending::Hello,
        );
    }

    pub(crate) fn lost(&mut self) {
        self.engine.lost();
        self.pending.clear();
        self.placed = false;
    }

    pub(crate) fn tick(&mut self, wall: Timestamp) {
        self.ticks = self.ticks.wrapping_add(1);
        self.wall = wall;
        self.passphrase_tick();
    }

    pub(crate) fn hear(&mut self, msg: EngineMsg) {
        let was = self.watch_points();
        match msg {
            EngineMsg::Reply { id, refused } => {
                if let Some(asked) = self.pending.remove(&id) {
                    self.replied(asked, refused.as_ref());
                }
            }
            EngineMsg::Catalog {
                keyboards,
                zones,
                locales,
                themes,
            } => {
                self.catalog.learn(Learned {
                    keyboards,
                    zones,
                    locales,
                    themes,
                });
                if self.hello.at >= self.catalog.languages.len() {
                    self.hello.at = 0;
                }
                self.refill_from_catalog();
            }
            EngineMsg::SuggestedNames {
                id,
                username,
                hostname,
            } => self.hear_suggested_names(id, &username, &hostname),
            other => self.engine.hear(other),
        }
        self.follow_engine(&was);
    }

    pub(crate) fn hear_wifi(&mut self, news: WifiNews) {
        self.wifi.hear(news);
    }

    pub(crate) fn press(&mut self, key: &Key) {
        self.why = None;
        if *key == Key::Quit {
            self.effects.push(Effect::Quit);
            return;
        }
        if self.stopped.is_some() {
            return;
        }
        if self.open_terminal_screen().is_some() {
            if *key == Key::Enter && !self.busy() {
                self.close_terminal();
            }
            return;
        }
        if self.engine.in_control == Some(false) {
            if *key == Key::Enter {
                self.send(Request::TakeControl, Pending::TakeControl);
            }
            return;
        }
        if *key == Key::CancelInstall {
            if self.offers_cancel() && !self.busy() {
                self.ask_to_cancel();
            }
            return;
        }
        if self.cancel_waits_for_yes() {
            self.cancel_asked = false;
            if *key == Key::Enter && !self.busy() {
                self.send(Request::Cancel, Pending::Cancel);
            }
            if matches!(key, Key::Enter | Key::Escape) {
                return;
            }
        }
        self.cancel_asked = false;
        if *key == Key::Escape && !self.page_takes_escape() {
            if !self.busy() {
                self.back();
            }
            return;
        }
        if *key == Key::Enter && !self.page_takes_enter() {
            if !self.busy() {
                self.proceed();
            }
            return;
        }
        self.page_key(key);
    }

    #[must_use]
    pub(super) fn busy(&self) -> bool {
        self.engine.busy()
            || self
                .pending
                .values()
                .any(|asked| asked.pending.holds_the_page())
    }

    fn ask_to_cancel(&mut self) {
        if self.cancel_asked {
            self.cancel_asked = false;
            self.send(Request::Cancel, Pending::Cancel);
        } else {
            self.cancel_asked = true;
        }
    }

    #[must_use]
    pub(super) fn cancel_waits_for_yes(&self) -> bool {
        self.cancel_asked && self.offers_cancel()
    }

    #[must_use]
    pub(super) fn offers_cancel(&self) -> bool {
        let failure_offers = self.failed() && self.failure_actions().contains(&ErrorAction::Cancel);
        failure_offers || (self.locked && !self.failed() && self.engine.can_cancel())
    }

    pub(super) fn send(&mut self, request: Request, pending: Pending) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        let step = self.step;
        self.pending.insert(id, Asked { pending, step });
        self.effects.push(Effect::Send(ClientMsg { id, request }));
        id
    }

    #[must_use]
    pub(super) fn encrypt(&self) -> bool {
        match &self.engine.plan {
            Some(offered) if self.locked => offered.plan.body.encrypt,
            _ => self.disk.encrypt,
        }
    }

    #[must_use]
    pub(super) fn secure_boot_on(&self) -> bool {
        self.engine
            .machine
            .as_ref()
            .is_some_and(|machine| machine.secure_boot)
    }

    #[must_use]
    pub(super) fn steps(&self) -> Vec<Step> {
        steps(StepsShown {
            repair: self.engine.phase() == Some(Phase::Repairing) || self.step.repairs(),
            unfinished: self.engine.phase() == Some(Phase::Unfinished)
                || self.step == Step::Unfinished,
            encrypt: self.encrypt(),
            wifi: self.catalog.wifi,
            look: !self.catalog.themes.is_empty(),
        })
    }

    #[must_use]
    pub(super) fn first_open(&self) -> usize {
        let steps = self.steps();
        let first = if self.locked {
            Step::Keyboard
        } else if steps.first() == Some(&Step::Unfinished) {
            Step::Unfinished
        } else {
            Step::Hello
        };
        steps.iter().position(|step| *step == first).unwrap_or(0)
    }

    #[must_use]
    pub(super) fn index(&self) -> usize {
        self.steps()
            .iter()
            .position(|step| *step == self.step)
            .unwrap_or(0)
    }

    #[must_use]
    pub(super) fn can_back(&self) -> bool {
        if self.step.repairs() {
            return self.repair_back().is_some();
        }
        self.index() > self.first_open() && self.step != Step::Finish
    }

    pub(super) fn go(&mut self, to: Step) {
        let steps = self.steps();
        let Some(at) = steps.iter().position(|step| *step == to) else {
            return;
        };
        if at < self.first_open() || to == self.step {
            return;
        }
        if self.step == Step::Wifi {
            self.effects.push(Effect::Wifi(WifiCommand::Watch(false)));
        }
        self.step = to;
        self.problem = None;
        self.cancel_asked = false;
        self.log_pick.picking = false;
        self.entered();
    }

    pub(super) fn forward(&mut self) {
        let steps = self.steps();
        if let Some(next) = steps.get(self.index() + 1) {
            self.go(*next);
        }
    }

    pub(super) fn back(&mut self) {
        if !self.can_back() {
            return;
        }
        let leaving = self.step;
        self.refill(leaving);
        self.forget_secrets_of(leaving);
        self.problem = None;
        if leaving.repairs() {
            self.repair_go_back();
            return;
        }
        let steps = self.steps();
        self.go(steps[self.index() - 1]);
    }

    fn entered(&mut self) {
        match self.step {
            Step::Wifi => self.wifi_entered(),
            Step::Passphrase => self.passphrase_entered(),
            Step::Confirm => self.confirm_entered(),
            Step::Disk => self.disk_settle(),
            Step::Finish => self.finish_entered(),
            Step::RepairUnlock => self.repair_unlock_entered(),
            _ => {}
        }
    }

    pub(super) fn show_refusal(&mut self, refused: Option<&RequestRefusal>) {
        self.problem = refused.map(words::reply_words);
    }
}

#[cfg(test)]
impl Flow {
    pub(crate) fn account(&self) -> &AccountForm {
        &self.account
    }

    pub(crate) fn find_radio(&mut self) {
        self.catalog.wifi = true;
    }
}
