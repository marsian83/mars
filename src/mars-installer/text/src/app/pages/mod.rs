mod account;
mod confirm;
mod control;
mod disk;
mod disk_option;
mod finish;
mod hello;
mod keyboard;
mod labelled;
mod look;
mod passphrase;
mod recovery;
mod repair;
mod repair_actions;
mod repair_task;
mod review;
mod save_log;
mod unfinished;
mod wifi;
mod zone;

pub(crate) use account::AccountForm;
pub(crate) use confirm::ConfirmForm;
pub(crate) use disk::DiskForm;
pub(crate) use finish::FinishForm;
pub(crate) use hello::HelloForm;
pub(crate) use look::LookForm;
pub(crate) use passphrase::Measured;
pub(crate) use passphrase::PassphraseForm;
pub(crate) use recovery::RecoveryForm;
pub(crate) use repair::RepairForm;
pub(crate) use review::ReviewForm;
pub(crate) use save_log::LogPick;
pub(crate) use unfinished::UnfinishedForm;
pub(crate) use wifi::WifiForm;

use super::flow::Flow;
use super::step::Step;
use crate::draw::Dots;
use crate::draw::Hint;
use crate::draw::Page;
use crate::draw::Status;
use crate::draw::Tone;
use crate::input::Key;
use crate::words;
use crate::words::common;
use crate::words::keys;

const SPINNER: [char; 4] = ['-', '\\', '|', '/'];

impl Flow {
    #[must_use]
    pub(in crate::app) fn spinner(&self) -> char {
        let at = usize::try_from(self.ticks % 4).unwrap_or(0);
        SPINNER[at]
    }

    #[must_use]
    pub(in crate::app) fn page_takes_enter(&self) -> bool {
        match self.step {
            Step::Wifi => self.wifi.takes_keys(),
            Step::Finish | Step::RepairActions | Step::RepairTask => self.log_pick.picking,
            _ => false,
        }
    }

    #[must_use]
    pub(in crate::app) fn page_takes_escape(&self) -> bool {
        self.page_takes_enter()
    }

    pub(in crate::app) fn page_key(&mut self, key: &Key) {
        match self.step {
            Step::Unfinished => self.unfinished_key(key),
            Step::Hello => self.hello_key(key),
            Step::Disk => self.disk_key(key),
            Step::Confirm => self.confirm_key(key),
            Step::Keyboard => self.keyboard_key(key),
            Step::Account => self.account_key(key),
            Step::Passphrase => self.passphrase_key(key),
            Step::Recovery => self.recovery_key(key),
            Step::Wifi => self.wifi_key(key),
            Step::Zone => self.zone_key(key),
            Step::Look => self.look_key(key),
            Step::Review => self.review_key(key),
            Step::Finish => self.finish_key(key),
            Step::Repair => self.repair_find_key(key),
            Step::RepairUnlock => self.repair_unlock_key(key),
            Step::RepairActions => self.repair_actions_key(key),
            Step::RepairUndo => self.repair_undo_key(key),
            Step::RepairReinstall => {}
            Step::RepairTask => self.repair_task_key(key),
        }
    }

    pub(in crate::app) fn proceed(&mut self) {
        match self.step {
            Step::Unfinished => self.unfinished_proceed(),
            Step::Hello => self.hello_proceed(),
            Step::Disk => self.disk_proceed(),
            Step::Confirm => self.confirm_proceed(),
            Step::Keyboard => self.keyboard_proceed(),
            Step::Account => self.account_proceed(),
            Step::Passphrase => self.passphrase_proceed(),
            Step::Recovery => self.recovery_proceed(),
            Step::Wifi => self.wifi_proceed(),
            Step::Zone => self.zone_proceed(),
            Step::Look => self.look_proceed(),
            Step::Review => self.review_proceed(),
            Step::Finish => self.finish_proceed(),
            Step::Repair => self.repair_find_proceed(),
            Step::RepairUnlock => self.repair_unlock_proceed(),
            Step::RepairActions => self.repair_actions_proceed(),
            Step::RepairUndo => self.repair_undo_proceed(),
            Step::RepairReinstall => self.repair_reinstall_proceed(),
            Step::RepairTask => self.repair_task_proceed(),
        }
    }

    #[must_use]
    pub(crate) fn page(&self) -> Page {
        if let Some(stopped) = &self.stopped {
            return Page {
                title: stopped.clone(),
                ..Page::default()
            };
        }
        if let Some(screen) = self.open_terminal_screen() {
            return Self::terminal_page(screen);
        }
        if self.engine.in_control == Some(false) {
            return self.control_page();
        }
        let mut page = match self.step {
            Step::Unfinished => self.unfinished_page(),
            Step::Hello => self.hello_page(),
            Step::Disk => self.disk_page(),
            Step::Confirm => self.confirm_page(),
            Step::Keyboard => self.keyboard_page(),
            Step::Account => self.account_page(),
            Step::Passphrase => self.passphrase_page(),
            Step::Recovery => self.recovery_page(),
            Step::Wifi => self.wifi_page(),
            Step::Zone => self.zone_page(),
            Step::Look => self.look_page(),
            Step::Review => self.review_page(),
            Step::Finish => self.finish_page(),
            Step::Repair => self.repair_find_page(),
            Step::RepairUnlock => self.repair_unlock_page(),
            Step::RepairActions => self.repair_actions_page(),
            Step::RepairUndo => self.repair_undo_page(),
            Step::RepairReinstall => Self::repair_reinstall_page(),
            Step::RepairTask => self.repair_task_page(),
        };
        if self.can_back() && !self.page_takes_escape() {
            page.hints.push(Hint::new(keys::ESCAPE, common::BACK));
        }
        if self.offers_cancel() && !self.page_takes_escape() && !self.enter_cancels() {
            page.hints
                .push(Hint::new(keys::CANCEL, words::finish::CANCEL));
        }
        if self.cancel_waits_for_yes() {
            page.next = Some(Hint::new(keys::ENTER, words::finish::CANCEL));
        }
        if self.busy()
            && let Some(next) = &mut page.next
        {
            next.on = false;
        }
        page.dots = self.dots();
        page.status = self.status();
        page
    }

    fn dots(&self) -> Option<Dots> {
        let steps = self.steps();
        let first = steps.iter().position(|step| *step == Step::Hello)?;
        let last = steps.iter().position(|step| *step == Step::Review)?;
        let at = self.index();
        (at > first && at <= last).then(|| Dots {
            at: at - first,
            count: last - first + 1,
        })
    }

    fn status(&self) -> Option<Status> {
        let (text, tone) = if !self.engine.connected && self.step != Step::Hello {
            (words::DISCONNECTED.to_owned(), Tone::Danger)
        } else if self.cancel_waits_for_yes() {
            (words::finish::CANCEL_ASK.to_owned(), Tone::Danger)
        } else if let Some(problem) = &self.problem {
            (problem.clone(), Tone::Danger)
        } else if let Some(why) = &self.why {
            (why.clone(), Tone::Plain)
        } else if self.engine.critical() {
            (common::CRITICAL.to_owned(), Tone::Danger)
        } else if !self.engine.connected {
            (words::hello::WAITING.to_owned(), Tone::Quiet)
        } else {
            return None;
        };
        Some(Status { text, tone })
    }
}
