use mars_install_proto::AnswerProblem;
use mars_install_proto::CopilotKey;

use super::problems::Problems;

const RECORD_VERSION: u32 = 1;
const MAX_KEYS: usize = 8;
const LOWEST_KEY_CODE: u16 = 1;
const HIGHEST_KEY_CODE: u16 = 767;
const MODIFIER_CODES: [u16; 8] = [29, 42, 54, 56, 97, 100, 125, 126];

pub(super) fn check_copilot_key(key: &CopilotKey) -> Result<(), Vec<AnswerProblem>> {
    let mut problems = Problems::default();
    if key.version != RECORD_VERSION {
        problems.add(AnswerProblem::UnknownVersion);
    }
    if key.device.is_empty() || key.device.chars().any(char::is_control) {
        problems.add(AnswerProblem::NoDevice);
    }
    let Some((&last, before_last)) = key.press.split_last() else {
        problems.add(AnswerProblem::NoKeys);
        return problems.into_result();
    };
    if key.press.len() > MAX_KEYS {
        problems.add(AnswerProblem::TooManyKeys);
    }
    if !key
        .press
        .iter()
        .all(|code| (LOWEST_KEY_CODE..=HIGHEST_KEY_CODE).contains(code))
    {
        problems.add(AnswerProblem::KeyCodeOutOfRange);
    }
    if before_last.iter().any(|code| !is_modifier(*code)) {
        problems.add(AnswerProblem::KeyBeforeLast);
    }
    if is_modifier(last) {
        problems.add(AnswerProblem::ModifierLast);
    }
    problems.into_result()
}

fn is_modifier(code: u16) -> bool {
    MODIFIER_CODES.contains(&code)
}

#[cfg(test)]
mod tests {
    use mars_install_proto::CopilotDefault;

    use super::*;

    fn pressing(press: &[u16]) -> CopilotKey {
        CopilotKey {
            version: 1,
            device: "at-translated-set-2-keyboard".to_owned(),
            press: press.to_vec(),
            holds: true,
            burst_ms: 3,
            default: CopilotDefault::Dictation,
        }
    }

    #[test]
    fn modifiers_then_one_key_is_a_copilot_key() {
        assert_eq!(check_copilot_key(&pressing(&[125, 42, 194])), Ok(()));
        assert_eq!(check_copilot_key(&pressing(&[194])), Ok(()));
    }

    #[test]
    fn records_the_first_login_would_reject_are_refused() {
        let cases: [(&[u16], AnswerProblem); 5] = [
            (&[], AnswerProblem::NoKeys),
            (
                &[125, 42, 29, 56, 97, 100, 54, 126, 194],
                AnswerProblem::TooManyKeys,
            ),
            (&[125, 768], AnswerProblem::KeyCodeOutOfRange),
            (&[30, 194], AnswerProblem::KeyBeforeLast),
            (&[194, 125], AnswerProblem::ModifierLast),
        ];
        for (press, problem) in cases {
            let problems = check_copilot_key(&pressing(press)).unwrap_err();
            assert!(problems.contains(&problem), "{press:?}: {problems:?}");
        }
    }

    #[test]
    fn an_unknown_record_or_a_nameless_device_is_refused() {
        let mut key = pressing(&[194]);
        key.version = 2;
        key.device.clear();
        assert_eq!(
            check_copilot_key(&key),
            Err(vec![AnswerProblem::UnknownVersion, AnswerProblem::NoDevice])
        );
    }
}
