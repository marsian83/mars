use std::time::Instant;

use mars_install_proto::RequestRefusal;

use super::flow::Flow;
use super::pending::Asked;
use super::pending::Pending;
use super::step::Step;
use crate::words;
use crate::words::finish;

impl Flow {
    pub(super) fn replied(&mut self, asked: Asked, refused: Option<&RequestRefusal>) {
        let Asked { pending, step } = asked;
        if pending.belongs_to_its_step() && step != self.step {
            return;
        }
        if let Some(refused) = refused {
            self.refused(&pending, refused);
            return;
        }
        match pending {
            Pending::Hello
            | Pending::CheckShrink
            | Pending::CheckPassphrase
            | Pending::Rescan
            | Pending::Restart
            | Pending::Retry
            | Pending::Cancel
            | Pending::PowerOff
            | Pending::TryMars
            | Pending::SuggestNames
            | Pending::Unfinished
            | Pending::StartRepair
            | Pending::OpenTerminal
            | Pending::CloseTerminal
            | Pending::LeaveRepair => {}
            Pending::Unlock => {
                self.repair.secret.clear();
                self.go(Step::RepairActions);
            }
            Pending::RepairOrder => self.go(Step::RepairTask),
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
            Pending::User => self.user_accepted(),
            Pending::Language
            | Pending::RecoverySaved
            | Pending::Keyboard
            | Pending::Hostname
            | Pending::Passphrase
            | Pending::Wifi
            | Pending::Timezone
            | Pending::Theme => self.forward(),
            Pending::Finish => self.go(Step::Finish),
            Pending::SaveLog { name } => self.why = Some(finish::log_saved(&name)),
        }
    }

    fn refused(&mut self, pending: &Pending, refused: &RequestRefusal) {
        match pending {
            Pending::CheckPassphrase | Pending::Rescan | Pending::SuggestNames => {}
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
            Pending::Hello => self.stopped = Some(words::reply_words(refused)),
            Pending::Finish => {
                if let RequestRefusal::AnswersMissing { needs } = refused {
                    self.ask_what_is_missing(needs);
                }
                self.show_refusal(Some(refused));
            }
            Pending::Restart => {
                self.repair.restarting = false;
                self.show_refusal(Some(refused));
            }
            Pending::TakeControl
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
            | Pending::Retry
            | Pending::Cancel
            | Pending::PowerOff
            | Pending::TryMars
            | Pending::StartRepair
            | Pending::Unlock
            | Pending::RepairOrder
            | Pending::OpenTerminal
            | Pending::CloseTerminal
            | Pending::LeaveRepair => self.show_refusal(Some(refused)),
        }
    }
}
