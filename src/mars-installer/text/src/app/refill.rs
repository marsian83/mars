use mars_install_proto::AnswerKind;
use mars_install_proto::AnswerStatus;

use super::flow::Flow;
use super::step::Step;

const FILLED_FROM_ANSWERS: [Step; 6] = [
    Step::Hello,
    Step::Keyboard,
    Step::Account,
    Step::Passphrase,
    Step::Zone,
    Step::Look,
];

impl Flow {
    pub(super) fn refill_all(&mut self) {
        for step in FILLED_FROM_ANSWERS {
            self.refill(step);
        }
    }

    pub(super) fn refill_from_catalog(&mut self) {
        self.refill_language();
        self.refill_keyboard();
        self.refill_look();
    }

    pub(super) fn refill(&mut self, step: Step) {
        match step {
            Step::Hello => self.refill_language(),
            Step::Keyboard => self.refill_keyboard(),
            Step::Account => self.refill_account(),
            Step::Passphrase => self.refill_passphrase(),
            Step::Zone => self.refill_zone(),
            Step::Look => self.refill_look(),
            _ => {}
        }
    }

    fn refill_language(&mut self) {
        let Some(locale) = self
            .engine
            .answer_values()
            .and_then(|values| values.locale.as_deref())
        else {
            return;
        };
        if let Some(at) = self
            .catalog
            .languages
            .iter()
            .position(|language| language.locale == locale)
        {
            self.hello.at = at;
        }
    }

    fn refill_keyboard(&mut self) {
        let Some(held) = self
            .engine
            .answer_values()
            .and_then(|values| values.keyboard.as_ref())
        else {
            return;
        };
        if let Some(keyboard) = self.catalog.keyboard_of(&held.layout, &held.variant) {
            keyboard.id.clone_into(&mut self.keyboard.chosen);
            self.keyboard.query.clear();
        }
    }

    fn refill_account(&mut self) {
        let Some(values) = self.engine.answer_values() else {
            return;
        };
        let held_user = values.user.clone();
        let held_host = values.hostname.clone();
        let form = &mut self.account;
        if let Some(user) = held_user {
            form.full_name.set(&user.full_name);
            form.user_name.set(&user.name);
            form.user_name_edited = true;
            form.password.clear();
            form.repeat.clear();
            form.repeat_touched = false;
            form.user_problem = None;
        }
        if let Some(host) = held_host {
            form.host_name = host;
        }
    }

    fn refill_passphrase(&mut self) {
        let Some(state) = &self.engine.state else {
            return;
        };
        if !state.answers.contains_key(&AnswerKind::DiskPassphrase) {
            return;
        }
        self.passphrase.same = state.passphrase_same_as_login;
        self.passphrase.value.clear();
        self.passphrase.repeat.clear();
        self.passphrase.warned = false;
    }

    fn refill_zone(&mut self) {
        let Some(zone) = self
            .engine
            .answer_values()
            .and_then(|values| values.zone.clone())
        else {
            return;
        };
        self.zone.chosen = zone;
        self.zone.query.clear();
    }

    fn refill_look(&mut self) {
        let Some(theme) = self
            .engine
            .answer_values()
            .and_then(|values| values.theme.as_deref())
        else {
            return;
        };
        if let Some(at) = self
            .catalog
            .themes
            .iter()
            .position(|known| known.id == theme)
        {
            self.look.at = at;
        }
    }

    #[must_use]
    pub(super) fn account_kept(&self) -> bool {
        let Some(state) = &self.engine.state else {
            return false;
        };
        let held = state.answer_values.user.as_ref();
        state.answers.get(&AnswerKind::User) == Some(&AnswerStatus::Valid)
            && held.is_some_and(|user| {
                user.name == self.account.user_name.text()
                    && user.full_name == self.account.full_name.text().trim()
            })
    }

    #[must_use]
    pub(super) fn hostname_held(&self) -> bool {
        let Some(state) = &self.engine.state else {
            return false;
        };
        state.answers.get(&AnswerKind::Hostname) == Some(&AnswerStatus::Valid)
            && state.answer_values.hostname.as_deref() == Some(self.account.host_name.as_str())
    }
}
