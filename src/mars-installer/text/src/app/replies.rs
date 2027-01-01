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
        let shown = !pending.belongs_to_its_step() || step == self.step;
        match refused {
            Some(refused) => self.refused(&pending, refused, shown),
            None => self.accepted(&pending, shown),
        }
    }

    fn accepted(&mut self, pending: &Pending, shown: bool) {
        match pending {
            Pending::Unlock => self.repair.secret.clear(),
            Pending::Confirm => {
                self.locked = true;
                self.locked_at = Some(Instant::now());
            }
            Pending::User => self.forget_secrets_of(Step::Account),
            Pending::Passphrase => self.forget_secrets_of(Step::Passphrase),
            Pending::Cancel => self.cancel_asked = false,
            Pending::SaveLog { name } => {
                self.why = Some(finish::log_saved(name));
                return;
            }
            _ => {}
        }
        if shown {
            self.move_on_after(pending);
        }
    }

    fn move_on_after(&mut self, pending: &Pending) {
        match pending {
            Pending::Unlock => self.go(Step::RepairActions),
            Pending::RepairOrder => self.go(Step::RepairTask),
            Pending::TakeControl => self.placed = false,
            Pending::Plan => {
                self.confirm.reset();
                self.go(Step::Confirm);
            }
            Pending::User => self.send_hostname(),
            Pending::Confirm
            | Pending::Language
            | Pending::RecoverySaved
            | Pending::Keyboard
            | Pending::Hostname
            | Pending::Passphrase
            | Pending::Wifi
            | Pending::Timezone
            | Pending::Theme => self.forward(),
            Pending::Finish => self.go(Step::Finish),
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
            | Pending::LeaveRepair
            | Pending::SaveLog { .. } => {}
        }
    }

    fn refused(&mut self, pending: &Pending, refused: &RequestRefusal, shown: bool) {
        match pending {
            Pending::CheckPassphrase | Pending::Rescan | Pending::SuggestNames => return,
            Pending::SaveLog { .. } => {
                self.problem = Some(finish::LOG_FAILED.to_owned());
                return;
            }
            Pending::Hello => {
                self.stopped = Some(words::reply_words(refused));
                return;
            }
            Pending::User => {
                self.account.user_problem = Some(words::reply_words(refused));
                return;
            }
            Pending::Unlock => {
                self.repair.secret.clear();
                if self.step == Step::RepairUnlock {
                    self.repair.secret_problem = Some(words::reply_words(refused));
                    return;
                }
            }
            Pending::Unfinished => self.unfinished.warned = false,
            Pending::Restart => self.repair.restarting = false,
            Pending::Cancel => self.cancel_asked = false,
            _ => {}
        }
        if !shown {
            return;
        }
        if let (Pending::Finish, RequestRefusal::AnswersMissing { needs }) = (pending, refused) {
            self.ask_what_is_missing(needs);
        }
        self.show_refusal(Some(refused));
    }
}
