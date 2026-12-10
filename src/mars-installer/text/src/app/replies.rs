use std::time::Instant;

use mars_install_proto::RequestRefusal;

use super::flow::Flow;
use super::pages::Restart;
use super::pending::Pending;
use super::step::Step;
use crate::words;
use crate::words::finish;

impl Flow {
    pub(super) fn replied(&mut self, pending: Pending, refused: Option<RequestRefusal>) {
        if let Some(refused) = &refused {
            self.refused(pending, refused);
            return;
        }
        match pending {
            Pending::Hello
            | Pending::CheckShrink
            | Pending::CheckPassphrase
            | Pending::Rescan
            | Pending::Restart
            | Pending::Unfinished
            | Pending::StartRepair
            | Pending::LeaveRepair => {}
            Pending::Unlock => {
                self.repair.secret.clear();
                self.go(Step::RepairActions);
            }
            Pending::RepairOrder => self.go(Step::RepairTask),
            Pending::OpenTerminal => self.repair.terminal_wanted = true,
            Pending::TakeControl => self.placed = false,
            Pending::Plan => {
                self.confirm.reset();
                self.go(Step::Confirm);
            }
            Pending::Confirm => {
                self.locked = true;
                self.locked_at = Some(Instant::now());
                self.forward();
            }
            Pending::User => self.send_hostname(),
            Pending::RecoverySaved => {
                self.recovery.acked = true;
                self.forward();
            }
            Pending::Language
            | Pending::Keyboard
            | Pending::Hostname
            | Pending::Passphrase
            | Pending::Wifi
            | Pending::Timezone
            | Pending::Theme => self.forward(),
            Pending::Finish => self.go(Step::Finish),
            Pending::Retry => self.engine.failure = None,
            Pending::SaveLog { name } => self.why = Some(finish::log_saved(&name)),
        }
    }

    fn refused(&mut self, pending: Pending, refused: &RequestRefusal) {
        match pending {
            Pending::CheckPassphrase | Pending::Rescan => {}
            Pending::User => self.account.user_problem = Some(words::reply_words(refused)),
            Pending::SaveLog { .. } => self.problem = Some(finish::LOG_FAILED.to_owned()),
            Pending::Unfinished => {
                self.unfinished.warned = false;
                self.show_refusal(Some(refused));
            }
            Pending::Unlock if self.step == Step::RepairUnlock => {
                self.repair.secret.clear();
                self.repair.secret_problem = Some(words::reply_words(refused));
            }
            Pending::Restart => {
                self.repair.restart = Restart::NotAsked;
                self.show_refusal(Some(refused));
            }
            Pending::Hello
            | Pending::TakeControl
            | Pending::Language
            | Pending::Plan
            | Pending::CheckShrink
            | Pending::Confirm
            | Pending::Keyboard
            | Pending::Hostname
            | Pending::Passphrase
            | Pending::RecoverySaved
            | Pending::Wifi
            | Pending::Timezone
            | Pending::Theme
            | Pending::Finish
            | Pending::Retry
            | Pending::StartRepair
            | Pending::Unlock
            | Pending::RepairOrder
            | Pending::OpenTerminal
            | Pending::LeaveRepair => self.show_refusal(Some(refused)),
        }
    }
}
