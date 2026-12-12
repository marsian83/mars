use std::path::PathBuf;

use mars_install_proto::CopilotDefault as AnswerDefault;
use mars_install_proto::CopilotKey as AnswerKey;

use crate::answers::FinalAnswers;
use crate::steps::apply::InstallAnswers;
use crate::steps::target::Account;
use crate::steps::target::CopilotDefault;
use crate::steps::target::CopilotKey;
use crate::steps::target::HardwareClock;
use crate::steps::target::Keyboard;
use crate::steps::target::StateSeed;
use crate::steps::target::ThemeChoice;

pub(super) fn install_answers(
    answers: &FinalAnswers,
    clock: HardwareClock,
    wifi_profile: Option<PathBuf>,
) -> InstallAnswers {
    InstallAnswers {
        hostname: answers.hostname.clone(),
        locale: answers.locale.clone(),
        keyboard: Keyboard {
            console_keymap: answers.keyboard.keymap.clone(),
            xkb_layout: answers.keyboard.layout.clone(),
            xkb_model: String::new(),
            xkb_variant: answers.keyboard.variant.clone(),
            xkb_options: String::new(),
        },
        timezone: answers.zone.clone(),
        account: Account {
            username: answers.user.name.clone(),
            full_name: answers.user.full_name.clone(),
        },
        theme: answers.theme.as_ref().map(|scheme| ThemeChoice {
            scheme: scheme.clone(),
            accent: None,
        }),
        wifi_profile,
        copilot_key: answers.copilot_key.as_ref().map(copilot_key),
        hardware_clock: clock,
        secure_boot_after_first_start: answers.secure_boot_after_first_start,
        state_seed: StateSeed::on_the_medium(),
    }
}

fn copilot_key(answer: &AnswerKey) -> CopilotKey {
    CopilotKey {
        device: answer.device.clone(),
        press: answer.press.clone(),
        holds: answer.holds,
        burst_ms: answer.burst_ms,
        default: match answer.default {
            AnswerDefault::Dictation => CopilotDefault::Dictation,
            AnswerDefault::RightCtrl => CopilotDefault::RightCtrl,
        },
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mars_install_proto::Secret;

    use super::*;
    use crate::answers::KeyboardChoice;
    use crate::answers::UserAccount;

    fn answers() -> FinalAnswers {
        FinalAnswers {
            keyboard: KeyboardChoice {
                layout: "de".to_owned(),
                variant: "nodeadkeys".to_owned(),
                keymap: "de-latin1-nodeadkeys".to_owned(),
            },
            locale: "de_DE.UTF-8".to_owned(),
            zone: "Europe/Berlin".to_owned(),
            hostname: "alice-laptop".to_owned(),
            user: UserAccount {
                name: "alice".to_owned(),
                full_name: "Alice".to_owned(),
                password: Arc::new(Secret::new("correct horse".to_owned())),
            },
            theme: Some("nord".to_owned()),
            wifi_ssid: Some("Home".to_owned()),
            secure_boot_after_first_start: false,
            copilot_key: Some(AnswerKey {
                version: 1,
                device: "AT Translated Set 2 keyboard".to_owned(),
                press: vec![125, 42, 110],
                holds: true,
                burst_ms: 30,
                default: AnswerDefault::RightCtrl,
            }),
        }
    }

    #[test]
    fn the_answers_map_field_for_field() {
        let profile = PathBuf::from("/var/lib/iwd/Home.psk");
        let mapped = install_answers(&answers(), HardwareClock::Local, Some(profile.clone()));
        assert_eq!(
            mapped.keyboard,
            Keyboard {
                console_keymap: "de-latin1-nodeadkeys".to_owned(),
                xkb_layout: "de".to_owned(),
                xkb_model: String::new(),
                xkb_variant: "nodeadkeys".to_owned(),
                xkb_options: String::new(),
            }
        );
        assert!(mapped.keyboard.is_well_formed());
        assert_eq!(mapped.timezone, "Europe/Berlin");
        assert_eq!(mapped.account.username, "alice");
        assert_eq!(
            mapped.theme,
            Some(ThemeChoice {
                scheme: "nord".to_owned(),
                accent: None,
            })
        );
        assert_eq!(mapped.wifi_profile, Some(profile));
        assert_eq!(mapped.hardware_clock, HardwareClock::Local);
        let key = mapped.copilot_key.unwrap();
        assert_eq!(key.press, [125, 42, 110]);
        assert_eq!(key.default, CopilotDefault::RightCtrl);
        assert!(!mapped.secure_boot_after_first_start);
        let mut asked = answers();
        asked.secure_boot_after_first_start = true;
        let asked = install_answers(&asked, HardwareClock::Utc, None);
        assert!(asked.secure_boot_after_first_start);
    }
}
