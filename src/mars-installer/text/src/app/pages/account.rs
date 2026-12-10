use mars_install_proto::Answer;
use mars_install_proto::Request;
use mars_install_proto::Secret;

use super::labelled::labelled_field;
use crate::app::flow::Flow;
use crate::app::pending::Pending;
use crate::draw::Hint;
use crate::draw::Page;
use crate::draw::Row;
use crate::draw::Tone;
use crate::field::Edit;
use crate::field::TextField;
use crate::input::Key;
use crate::words::account;
use crate::words::common;
use crate::words::keys;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum AccountFocus {
    #[default]
    FullName,
    UserName,
    Password,
    Repeat,
}

const ORDER: [AccountFocus; 4] = [
    AccountFocus::FullName,
    AccountFocus::UserName,
    AccountFocus::Password,
    AccountFocus::Repeat,
];

#[derive(Default)]
pub(crate) struct AccountForm {
    pub(crate) full_name: TextField,
    pub(crate) user_name: TextField,
    pub(crate) password: TextField,
    pub(crate) repeat: TextField,
    pub(crate) host_name: String,
    pub(crate) suggestion: Option<Suggestion>,
    pub(crate) user_name_edited: bool,
    pub(crate) repeat_touched: bool,
    pub(crate) user_problem: Option<String>,
    pub(crate) focus: AccountFocus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Suggestion {
    id: u64,
    from_full_name: bool,
}

impl AccountForm {
    #[must_use]
    fn mismatch(&self) -> bool {
        self.repeat_touched && !self.repeat.is_empty() && self.password.text() != self.repeat.text()
    }

    #[must_use]
    fn complete(&self, kept: bool) -> bool {
        let password_given = if self.password.is_empty() {
            kept && self.repeat.is_empty()
        } else {
            self.password.text() == self.repeat.text()
        };
        !self.full_name.text().trim().is_empty()
            && !self.user_name.is_empty()
            && !self.host_name.is_empty()
            && password_given
    }

    fn field_mut(&mut self, focus: AccountFocus) -> &mut TextField {
        match focus {
            AccountFocus::FullName => &mut self.full_name,
            AccountFocus::UserName => &mut self.user_name,
            AccountFocus::Password => &mut self.password,
            AccountFocus::Repeat => &mut self.repeat,
        }
    }

    fn move_focus(&mut self, by: isize) -> bool {
        let at = ORDER
            .iter()
            .position(|focus| *focus == self.focus)
            .unwrap_or(0);
        let Some(next) = at.checked_add_signed(by).and_then(|at| ORDER.get(at)) else {
            return false;
        };
        self.focus = *next;
        true
    }
}

impl Flow {
    pub(in crate::app) fn account_key(&mut self, key: &Key) {
        let by = match key {
            Key::Tab | Key::Down => 1,
            Key::BackTab | Key::Up => -1,
            _ => 0,
        };
        if by != 0 {
            self.account.move_focus(by);
            return;
        }
        let focus = self.account.focus;
        if self.account.field_mut(focus).edit(key) != Edit::Changed {
            return;
        }
        self.problem = None;
        let form = &mut self.account;
        match focus {
            AccountFocus::FullName if !form.user_name_edited => {
                let full_name = form.full_name.text().to_owned();
                self.suggest_names(full_name, true);
            }
            AccountFocus::UserName => {
                form.user_name_edited = !form.user_name.is_empty();
                form.user_problem = None;
                let user_name = form.user_name.text().to_owned();
                self.suggest_names(user_name, false);
            }
            AccountFocus::Repeat => {
                form.repeat_touched =
                    form.repeat.text().chars().count() >= form.password.text().chars().count();
            }
            AccountFocus::FullName | AccountFocus::Password => {}
        }
    }

    fn suggest_names(&mut self, from: String, from_full_name: bool) {
        let id = self.send(
            Request::SuggestNames { full_name: from },
            Pending::SuggestNames,
        );
        self.account.suggestion = Some(Suggestion { id, from_full_name });
    }

    pub(in crate::app) fn hear_suggested_names(
        &mut self,
        id: u64,
        user_name: &str,
        host_name: &str,
    ) {
        let form = &mut self.account;
        let Some(suggestion) = form.suggestion.filter(|asked| asked.id == id) else {
            return;
        };
        form.suggestion = None;
        if suggestion.from_full_name && !form.user_name_edited {
            form.user_name.set(user_name);
        }
        host_name.clone_into(&mut form.host_name);
    }

    pub(in crate::app) fn account_proceed(&mut self) {
        let kept = self.account_kept();
        if !self.account.complete(kept) {
            if !self.account.move_focus(1) {
                self.why = Some(account::FILL_FIRST.to_owned());
            }
            return;
        }
        self.problem = None;
        if kept && self.account.password.is_empty() {
            self.send_hostname();
            return;
        }
        let answer = Answer::User {
            name: self.account.user_name.text().to_owned(),
            full_name: self.account.full_name.text().trim().to_owned(),
            password: Secret::new(self.account.password.text().to_owned()),
        };
        self.problem = None;
        self.account.user_problem = None;
        self.send(Request::Answer { answer }, Pending::User);
    }

    pub(in crate::app) fn user_accepted(&mut self) {
        self.account.password.clear();
        self.account.repeat.clear();
        self.account.repeat_touched = false;
        self.send_hostname();
    }

    fn send_hostname(&mut self) {
        if self.hostname_held() {
            self.forward();
            return;
        }
        let answer = Answer::Hostname {
            name: self.account.host_name.clone(),
        };
        self.send(Request::Answer { answer }, Pending::Hostname);
    }

    #[must_use]
    pub(in crate::app) fn account_page(&self) -> Page {
        let form = &self.account;
        let user_note = match &form.user_problem {
            Some(problem) => (problem.clone(), Tone::Danger),
            None => (account::home(form.user_name.text()), Tone::Quiet),
        };
        let repeat_note = form
            .mismatch()
            .then(|| (account::MISMATCH.to_owned(), Tone::Danger));
        let focused = |focus| form.focus == focus;
        let mut rows = vec![
            labelled_field(
                account::FULL_NAME,
                &form.full_name,
                false,
                Some(account::FULL_NAME_HINT),
                None,
            )
            .focused_if(focused(AccountFocus::FullName)),
            labelled_field(
                account::USER_NAME,
                &form.user_name,
                false,
                Some(account::USER_NAME_HINT),
                Some(user_note),
            )
            .focused_if(focused(AccountFocus::UserName)),
            labelled_field(account::PASSWORD, &form.password, true, None, None)
                .focused_if(focused(AccountFocus::Password)),
            labelled_field(account::REPEAT, &form.repeat, true, None, repeat_note)
                .focused_if(focused(AccountFocus::Repeat)),
        ];
        if !form.host_name.is_empty() {
            rows.push(Row::text(&account::host(&form.host_name), Tone::Quiet));
        }
        Page {
            title: account::TITLE.to_owned(),
            line: account::LINE.to_owned(),
            rows,
            hints: vec![Hint::new(keys::TAB, keys::NEXT_FIELD)],
            next: Some(
                Hint::new(keys::ENTER, common::NEXT).on_if(form.complete(self.account_kept())),
            ),
            ..Page::default()
        }
    }
}
