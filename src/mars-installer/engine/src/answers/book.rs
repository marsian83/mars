use std::collections::BTreeMap;
use std::sync::Arc;

use mars_install_proto::Answer;
use mars_install_proto::AnswerKind;
use mars_install_proto::AnswerProblem;
use mars_install_proto::AnswerStatus;
use mars_install_proto::CopilotKey;
use mars_install_proto::PassphraseStrength;
use mars_install_proto::Secret;

use super::AnswerRules;
use super::FinalAnswers;
use super::KeyboardChoice;
use super::TypableSet;
use super::UserAccount;
use super::account;
use super::copilot_key;
use super::hostname;
use super::keymap;
use super::passphrase;
use super::passphrase::PassphraseAnswer;
use super::passphrase::PassphraseContext;
use super::timezone;
use super::username;

const ALWAYS_NEEDED: [AnswerKind; 5] = [
    AnswerKind::Keyboard,
    AnswerKind::Language,
    AnswerKind::Timezone,
    AnswerKind::Hostname,
    AnswerKind::User,
];

#[derive(Default)]
pub struct AnswerBook {
    keyboard: Option<KeyboardEntry>,
    locale: Option<String>,
    zone: Option<String>,
    hostname: Option<String>,
    user: Option<UserAccount>,
    passphrase: Option<PassphraseEntry>,
    theme: Option<String>,
    copy_wifi: Option<bool>,
    secure_boot_after_first_start: Option<bool>,
    copilot_key: Option<Option<CopilotKey>>,
}

struct KeyboardEntry {
    choice: KeyboardChoice,
    typable: Typability,
}

enum Typability {
    Loading,
    Known(TypableSet),
    Unreadable,
}

struct PassphraseEntry {
    value: Arc<Secret>,
    accepted_untypable: Vec<usize>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Recorded {
    Taken,
    LoadKeymap(String),
}

impl AnswerBook {
    pub fn record(
        &mut self,
        rules: &AnswerRules,
        answer: Answer,
    ) -> Result<Recorded, Vec<AnswerProblem>> {
        match answer {
            Answer::Keyboard {
                layout,
                variant,
                keymap,
            } => {
                return self.record_keyboard(
                    rules,
                    KeyboardChoice {
                        layout,
                        variant,
                        keymap,
                    },
                );
            }
            Answer::Language { locale } => {
                in_list(&rules.locales, &locale, AnswerProblem::UnknownLocale)?;
                self.locale = Some(locale);
            }
            Answer::Timezone { zone } => self.record_zone(rules, zone)?,
            Answer::Hostname { name } => {
                hostname::check_hostname(&name)?;
                self.hostname = Some(name);
            }
            Answer::User {
                name,
                full_name,
                password,
            } => self.record_user(UserAccount {
                name,
                full_name,
                password: Arc::new(password),
            })?,
            Answer::DiskPassphrase {
                value,
                repeat,
                accept_weak,
                accept_untypable,
            } => self.record_passphrase(value, &repeat, accept_weak, accept_untypable)?,
            Answer::Theme { name } => {
                in_list(&rules.themes, &name, AnswerProblem::UnknownTheme)?;
                self.theme = Some(name);
            }
            Answer::Wifi { copy_profile } => self.copy_wifi = Some(copy_profile),
            Answer::SecureBootAfterFirstStart { enroll } => {
                self.secure_boot_after_first_start = Some(enroll);
            }
            Answer::CopilotKey { key } => self.record_copilot_key(key)?,
        }
        Ok(Recorded::Taken)
    }

    fn record_zone(&mut self, rules: &AnswerRules, zone: String) -> Result<(), Vec<AnswerProblem>> {
        if !timezone::zone_exists(&rules.zoneinfo_dir, &zone) {
            return Err(vec![AnswerProblem::UnknownZone]);
        }
        self.zone = Some(zone);
        Ok(())
    }

    fn record_copilot_key(&mut self, key: Option<CopilotKey>) -> Result<(), Vec<AnswerProblem>> {
        if let Some(key) = &key {
            copilot_key::check_copilot_key(key)?;
        }
        self.copilot_key = Some(key);
        Ok(())
    }

    fn record_keyboard(
        &mut self,
        rules: &AnswerRules,
        choice: KeyboardChoice,
    ) -> Result<Recorded, Vec<AnswerProblem>> {
        if !keymap::is_layout_name(&choice.layout) || !keymap::is_variant_name(&choice.variant) {
            return Err(vec![AnswerProblem::UnknownLayout]);
        }
        if !keymap::keymap_exists(&rules.keymaps_dir, &choice.keymap) {
            return Err(vec![AnswerProblem::UnknownKeymap]);
        }
        let load = Recorded::LoadKeymap(choice.keymap.clone());
        self.keyboard = Some(KeyboardEntry {
            choice,
            typable: Typability::Loading,
        });
        Ok(load)
    }

    fn record_user(&mut self, user: UserAccount) -> Result<(), Vec<AnswerProblem>> {
        let checks = [
            username::check_username(&user.name),
            account::check_full_name(&user.full_name),
            account::check_login_password(user.password.expose()),
        ];
        let problems: Vec<AnswerProblem> = checks
            .into_iter()
            .filter_map(Result::err)
            .flatten()
            .collect();
        if !problems.is_empty() {
            return Err(problems);
        }
        self.user = Some(user);
        Ok(())
    }

    fn record_passphrase(
        &mut self,
        value: Secret,
        repeat: &Secret,
        accept_weak: bool,
        accept_untypable: bool,
    ) -> Result<(), Vec<AnswerProblem>> {
        let answer = PassphraseAnswer {
            value: value.expose(),
            repeat: repeat.expose(),
            accept_weak,
            accept_untypable,
        };
        let context = self.passphrase_context();
        let strength = if self.keymap_loading() {
            passphrase::judge_before_keymap(&answer, &context)?
        } else {
            passphrase::judge_passphrase(&answer, &context)?
        };
        self.passphrase = Some(PassphraseEntry {
            value: Arc::new(value),
            accepted_untypable: strength.untypable,
        });
        Ok(())
    }

    pub fn learn_typable(&mut self, keymap: &str, typable: Option<TypableSet>) {
        let Some(keyboard) = &mut self.keyboard else {
            return;
        };
        if keyboard.choice.keymap != keymap {
            return;
        }
        keyboard.typable = typable.map_or(Typability::Unreadable, Typability::Known);
    }

    #[must_use]
    pub fn passphrase_strength(&self, value: &str) -> PassphraseStrength {
        passphrase::passphrase_strength(value, &self.passphrase_context())
    }

    fn passphrase_context(&self) -> PassphraseContext<'_> {
        let user = self.user.as_ref();
        PassphraseContext {
            username: user.map(|user| user.name.as_str()),
            full_name: user.map(|user| user.full_name.as_str()),
            hostname: self.hostname.as_deref(),
            login_password: user.map(|user| user.password.expose()),
            typable: self.typable(),
        }
    }

    fn keymap_loading(&self) -> bool {
        self.keyboard
            .as_ref()
            .is_some_and(|keyboard| matches!(keyboard.typable, Typability::Loading))
    }

    fn typable(&self) -> Option<&TypableSet> {
        match &self.keyboard.as_ref()?.typable {
            Typability::Known(typable) => Some(typable),
            Typability::Loading | Typability::Unreadable => None,
        }
    }

    #[must_use]
    pub fn statuses(&self) -> BTreeMap<AnswerKind, AnswerStatus> {
        let mut statuses = BTreeMap::new();
        let given = [
            (AnswerKind::Language, self.locale.is_some()),
            (AnswerKind::Timezone, self.zone.is_some()),
            (AnswerKind::Hostname, self.hostname.is_some()),
            (AnswerKind::User, self.user.is_some()),
            (AnswerKind::Theme, self.theme.is_some()),
            (AnswerKind::Wifi, self.copy_wifi.is_some()),
            (
                AnswerKind::SecureBootAfterFirstStart,
                self.secure_boot_after_first_start.is_some(),
            ),
            (AnswerKind::CopilotKey, self.copilot_key.is_some()),
        ];
        for (kind, _) in given.into_iter().filter(|(_, given)| *given) {
            statuses.insert(kind, AnswerStatus::Valid);
        }
        if let Some(keyboard) = &self.keyboard {
            statuses.insert(AnswerKind::Keyboard, keyboard_status(&keyboard.typable));
        }
        if let Some(status) = self.passphrase_status() {
            statuses.insert(AnswerKind::DiskPassphrase, status);
        }
        statuses
    }

    fn passphrase_status(&self) -> Option<AnswerStatus> {
        let entry = self.passphrase.as_ref()?;
        let Some(typable) = self.typable() else {
            return Some(invalid(AnswerProblem::KeyboardFirst));
        };
        let untypable = typable.untypable_positions(entry.value.expose());
        let accepted = untypable
            .iter()
            .all(|position| entry.accepted_untypable.contains(position));
        Some(if accepted {
            AnswerStatus::Valid
        } else {
            invalid(AnswerProblem::Untypable)
        })
    }

    #[must_use]
    pub fn missing(&self, encrypt: bool) -> Vec<AnswerKind> {
        let statuses = self.statuses();
        let passphrase = encrypt.then_some(AnswerKind::DiskPassphrase);
        ALWAYS_NEEDED
            .into_iter()
            .chain(passphrase)
            .filter(|kind| statuses.get(kind) != Some(&AnswerStatus::Valid))
            .collect()
    }

    #[must_use]
    pub fn valid_passphrase(&self) -> Option<Arc<Secret>> {
        let valid = self.passphrase_status() == Some(AnswerStatus::Valid);
        let entry = self.passphrase.as_ref().filter(|_| valid)?;
        Some(Arc::clone(&entry.value))
    }

    #[must_use]
    pub fn final_answers(&self) -> Option<FinalAnswers> {
        let keyboard = self
            .keyboard
            .as_ref()
            .filter(|_| self.typable().is_some())?;
        let user = self.user.as_ref()?;
        Some(FinalAnswers {
            keyboard: keyboard.choice.clone(),
            locale: self.locale.clone()?,
            zone: self.zone.clone()?,
            hostname: self.hostname.clone()?,
            user: UserAccount {
                name: user.name.clone(),
                full_name: user.full_name.clone(),
                password: Arc::clone(&user.password),
            },
            theme: self.theme.clone(),
            copy_wifi: self.copy_wifi.unwrap_or_default(),
            secure_boot_after_first_start: self.secure_boot_after_first_start.unwrap_or_default(),
            copilot_key: self.copilot_key.clone().flatten(),
        })
    }
}

fn in_list(list: &[String], value: &str, problem: AnswerProblem) -> Result<(), Vec<AnswerProblem>> {
    if list.iter().any(|known| known == value) {
        Ok(())
    } else {
        Err(vec![problem])
    }
}

fn keyboard_status(typable: &Typability) -> AnswerStatus {
    match typable {
        Typability::Loading | Typability::Known(_) => AnswerStatus::Valid,
        Typability::Unreadable => invalid(AnswerProblem::UnknownKeymap),
    }
}

fn invalid(problem: AnswerProblem) -> AnswerStatus {
    AnswerStatus::Invalid {
        problems: vec![problem],
    }
}

#[cfg(test)]
mod tests;
