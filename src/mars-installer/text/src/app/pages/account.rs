use mars_install_proto::Answer;
use mars_install_proto::AnswerProblem;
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
use crate::words;
use crate::words::account;
use crate::words::common;
use crate::words::keys;

const USER_NAME_MOST: usize = 32;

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
    pub(crate) user_name_edited: bool,
    pub(crate) repeat_touched: bool,
    pub(crate) user_problem: Option<String>,
    pub(crate) focus: AccountFocus,
}

impl AccountForm {
    #[must_use]
    pub(crate) fn host_name(&self) -> String {
        if self.user_name.is_empty() {
            String::new()
        } else {
            format!("{}{}", self.user_name.text(), account::HOST_SUFFIX)
        }
    }

    #[must_use]
    fn user_ok(&self) -> bool {
        is_user_name(self.user_name.text())
    }

    #[must_use]
    fn mismatch(&self) -> bool {
        self.repeat_touched && !self.repeat.is_empty() && self.password.text() != self.repeat.text()
    }

    #[must_use]
    fn complete(&self) -> bool {
        !self.full_name.text().trim().is_empty()
            && self.user_ok()
            && !self.password.is_empty()
            && self.password.text() == self.repeat.text()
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

#[must_use]
pub(crate) fn is_user_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_lowercase() || first == '_')
        && name.len() <= USER_NAME_MOST
        && chars.all(|rest| {
            rest.is_ascii_lowercase() || rest.is_ascii_digit() || rest == '_' || rest == '-'
        })
}

#[must_use]
pub(crate) fn user_name_from(full_name: &str) -> String {
    let first_word = full_name.split_whitespace().next().unwrap_or_default();
    let kept: String = first_word
        .to_lowercase()
        .chars()
        .filter(|letter| {
            letter.is_ascii_lowercase() || letter.is_ascii_digit() || matches!(letter, '_' | '-')
        })
        .collect();
    kept.trim_start_matches(|letter: char| !(letter.is_ascii_lowercase() || letter == '_'))
        .to_owned()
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
                let derived = user_name_from(form.full_name.text());
                form.user_name.set(&derived);
            }
            AccountFocus::UserName => {
                form.user_name_edited = !form.user_name.is_empty();
                form.user_problem = None;
            }
            AccountFocus::Repeat => {
                form.repeat_touched =
                    form.repeat.text().chars().count() >= form.password.text().chars().count();
            }
            AccountFocus::FullName | AccountFocus::Password => {}
        }
    }

    pub(in crate::app) fn account_proceed(&mut self) {
        if !self.account.complete() {
            if !self.account.move_focus(1) {
                self.why = Some(account::FILL_FIRST.to_owned());
            }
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

    pub(in crate::app) fn send_hostname(&mut self) {
        let answer = Answer::Hostname {
            name: self.account.host_name(),
        };
        self.send(Request::Answer { answer }, Pending::Hostname);
    }

    #[must_use]
    pub(in crate::app) fn account_page(&self) -> Page {
        let form = &self.account;
        let user_note = match &form.user_problem {
            Some(problem) => (problem.clone(), Tone::Danger),
            None if !form.user_name.is_empty() && !form.user_ok() => (
                words::problem_line(AnswerProblem::BadCharacter).to_owned(),
                Tone::Danger,
            ),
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
        let host = form.host_name();
        if !host.is_empty() {
            rows.push(Row::text(&account::host(&host), Tone::Quiet));
        }
        Page {
            title: account::TITLE.to_owned(),
            line: account::LINE.to_owned(),
            rows,
            hints: vec![Hint::new(keys::TAB, keys::NEXT_FIELD)],
            next: Some(Hint::new(keys::ENTER, common::NEXT).on_if(form.complete())),
            ..Page::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_account_name_comes_from_the_first_name() {
        assert_eq!(user_name_from("  Alice Martin"), "alice");
        assert_eq!(user_name_from("3D Bob"), "d");
        assert_eq!(user_name_from(""), "");
    }

    #[test]
    fn account_names_follow_the_engine_rules() {
        assert!(is_user_name("alice"));
        assert!(is_user_name("_bob-2"));
        assert!(!is_user_name("Alice"));
        assert!(!is_user_name("2alice"));
        assert!(!is_user_name(""));
    }
}
