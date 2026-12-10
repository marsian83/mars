use mars_install_proto::AnswerProblem;
use mars_install_proto::PassphraseStrength;
use mars_install_proto::StrengthFeedback;

use super::problems::Problems;
use super::strength;
use super::typable::TypableSet;

const MAX_PASSPHRASE_BYTES: usize = 512;
const LOWEST_STRONG_SCORE: u8 = 3;
const DISTRO_WORD: &str = "mars";

pub(super) struct PassphraseContext<'answers> {
    pub username: Option<&'answers str>,
    pub full_name: Option<&'answers str>,
    pub hostname: Option<&'answers str>,
    pub login_password: Option<&'answers str>,
    pub typable: Option<&'answers TypableSet>,
}

pub(super) struct PassphraseAnswer<'answer> {
    pub value: &'answer str,
    pub repeat: &'answer str,
    pub accept_weak: bool,
    pub accept_untypable: bool,
}

#[must_use]
pub(super) fn passphrase_strength(
    value: &str,
    context: &PassphraseContext<'_>,
) -> PassphraseStrength {
    let user_inputs: Vec<&str> = [context.username, context.full_name, context.hostname]
        .into_iter()
        .flatten()
        .chain([DISTRO_WORD])
        .collect();
    let estimate = strength::estimate(value, &user_inputs);
    let same_as_login = context.login_password == Some(value);
    let mut feedback = estimate.feedback;
    if same_as_login {
        feedback.insert(0, StrengthFeedback::SameAsLogin);
    }
    PassphraseStrength {
        score: estimate.score,
        weak: same_as_login || estimate.score < LOWEST_STRONG_SCORE,
        feedback,
        untypable: context
            .typable
            .map(|typable| typable.untypable_positions(value))
            .unwrap_or_default(),
    }
}

pub(super) fn judge_passphrase(
    answer: &PassphraseAnswer<'_>,
    context: &PassphraseContext<'_>,
) -> Result<PassphraseStrength, Vec<AnswerProblem>> {
    hard_rules(answer)?;
    if context.typable.is_none() {
        return Err(vec![AnswerProblem::KeyboardFirst]);
    }
    let strength = passphrase_strength(answer.value, context);
    let mut problems = Problems::default();
    if strength.weak && !answer.accept_weak {
        problems.add(AnswerProblem::Weak);
    }
    if !strength.untypable.is_empty() && !answer.accept_untypable {
        problems.add(AnswerProblem::Untypable);
    }
    problems.into_result().map(|()| strength)
}

pub(super) fn judge_before_keymap(
    answer: &PassphraseAnswer<'_>,
    context: &PassphraseContext<'_>,
) -> Result<PassphraseStrength, Vec<AnswerProblem>> {
    hard_rules(answer)?;
    let strength = passphrase_strength(answer.value, context);
    if strength.weak && !answer.accept_weak {
        return Err(vec![AnswerProblem::Weak]);
    }
    Ok(strength)
}

#[must_use]
pub(super) fn login_password_problems(password: &str, typable: &TypableSet) -> Vec<AnswerProblem> {
    let answer = PassphraseAnswer {
        value: password,
        repeat: password,
        accept_weak: true,
        accept_untypable: false,
    };
    if let Err(problems) = hard_rules(&answer) {
        return problems;
    }
    if typable.untypable_positions(password).is_empty() {
        Vec::new()
    } else {
        vec![AnswerProblem::Untypable]
    }
}

fn hard_rules(answer: &PassphraseAnswer<'_>) -> Result<(), Vec<AnswerProblem>> {
    if answer.value.is_empty() {
        return Err(vec![AnswerProblem::Empty]);
    }
    let mut problems = Problems::default();
    if answer.value != answer.repeat {
        problems.add(AnswerProblem::Mismatch);
    }
    if answer.value.chars().any(char::is_control) {
        problems.add(AnswerProblem::ControlCharacter);
    }
    if answer.value.len() > MAX_PASSPHRASE_BYTES {
        problems.add(AnswerProblem::TooLong);
    }
    problems.into_result()
}

#[cfg(test)]
mod tests {
    use super::*;

    const STRONG: &str = "violet anchor drifts under copper lanterns";

    fn context(typable: Option<&TypableSet>) -> PassphraseContext<'_> {
        PassphraseContext {
            username: Some("alice"),
            full_name: Some("Alice Example"),
            hostname: Some("alice-laptop"),
            login_password: Some("hunter2 hunter2"),
            typable,
        }
    }

    fn typed(value: &str) -> PassphraseAnswer<'_> {
        PassphraseAnswer {
            value,
            repeat: value,
            accept_weak: false,
            accept_untypable: false,
        }
    }

    #[test]
    fn a_long_unusual_passphrase_is_strong_and_typable() {
        let ascii = TypableSet::printable_ascii();
        let strength = judge_passphrase(&typed(STRONG), &context(Some(&ascii))).unwrap();
        assert_eq!(strength.score, 4);
        assert!(!strength.weak && strength.untypable.is_empty());
    }

    #[test]
    fn a_weak_passphrase_needs_its_own_tick() {
        let ascii = TypableSet::printable_ascii();
        let answer = typed("password1");
        assert_eq!(
            judge_passphrase(&answer, &context(Some(&ascii))),
            Err(vec![AnswerProblem::Weak])
        );
        let ticked = PassphraseAnswer {
            accept_weak: true,
            ..answer
        };
        let strength = judge_passphrase(&ticked, &context(Some(&ascii))).unwrap();
        assert!(strength.weak && strength.score <= 2);
        assert!(!strength.feedback.is_empty());
    }

    #[test]
    fn the_answers_themselves_make_a_passphrase_weak() {
        let strength = passphrase_strength("alice-laptop mars", &context(None));
        assert!(strength.weak, "{}", strength.score);
    }

    #[test]
    fn reusing_the_login_password_is_weak_whatever_it_scores() {
        let mut same = context(None);
        same.login_password = Some(STRONG);
        let strength = passphrase_strength(STRONG, &same);
        assert!(strength.weak);
        assert_eq!(
            strength.feedback.first(),
            Some(&StrengthFeedback::SameAsLogin)
        );
    }

    #[test]
    fn untypable_characters_need_their_own_tick_and_never_the_weak_one() {
        let ascii = TypableSet::printable_ascii();
        let value = format!("{STRONG} 日本");
        let answer = PassphraseAnswer {
            accept_weak: true,
            ..typed(&value)
        };
        assert_eq!(
            judge_passphrase(&answer, &context(Some(&ascii))),
            Err(vec![AnswerProblem::Untypable])
        );
        let ticked = PassphraseAnswer {
            accept_untypable: true,
            ..answer
        };
        let untypable = STRONG.chars().count() + 1;
        let strength = judge_passphrase(&ticked, &context(Some(&ascii))).unwrap();
        assert_eq!(strength.untypable, [untypable, untypable + 1]);
    }

    #[test]
    fn the_hard_rules_refuse_whatever_is_ticked() {
        let ascii = TypableSet::printable_ascii();
        let long = "a".repeat(513);
        let cases = [
            ("", "", AnswerProblem::Empty),
            (STRONG, "violet", AnswerProblem::Mismatch),
            (
                "violet\tanchor drifts under copper",
                "violet\tanchor drifts under copper",
                AnswerProblem::ControlCharacter,
            ),
            (long.as_str(), long.as_str(), AnswerProblem::TooLong),
        ];
        for (value, repeat, problem) in cases {
            let answer = PassphraseAnswer {
                value,
                repeat,
                accept_weak: true,
                accept_untypable: true,
            };
            let problems = judge_passphrase(&answer, &context(Some(&ascii))).unwrap_err();
            assert!(problems.contains(&problem), "{problem:?}: {problems:?}");
        }
    }

    #[test]
    fn the_keyboard_comes_before_the_passphrase() {
        assert_eq!(
            judge_passphrase(&typed(STRONG), &context(None)),
            Err(vec![AnswerProblem::KeyboardFirst])
        );
    }
}
