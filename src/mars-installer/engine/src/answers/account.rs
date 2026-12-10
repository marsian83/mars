use mars_install_proto::AnswerProblem;

use super::problems::Problems;

const MAX_FULL_NAME_CHARS: usize = 128;
const MAX_PASSWORD_BYTES: usize = 4096;
const GECOS_SEPARATORS: [char; 3] = [':', ',', '='];

pub(super) fn check_full_name(full_name: &str) -> Result<(), Vec<AnswerProblem>> {
    let mut problems = Problems::default();
    if full_name.chars().count() > MAX_FULL_NAME_CHARS {
        problems.add(AnswerProblem::TooLong);
    }
    if full_name.chars().any(char::is_control) {
        problems.add(AnswerProblem::ControlCharacter);
    }
    if full_name.contains(GECOS_SEPARATORS) {
        problems.add(AnswerProblem::BadCharacter);
    }
    problems.into_result()
}

pub(super) fn check_login_password(password: &str) -> Result<(), Vec<AnswerProblem>> {
    if password.is_empty() {
        return Err(vec![AnswerProblem::Empty]);
    }
    let mut problems = Problems::default();
    if password.len() > MAX_PASSWORD_BYTES {
        problems.add(AnswerProblem::TooLong);
    }
    if password.chars().any(char::is_control) {
        problems.add(AnswerProblem::ControlCharacter);
    }
    problems.into_result()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_name_may_be_empty_or_any_printable_text() {
        for name in [
            "",
            "Alice Example",
            "Charlie O'Brien",
            "Zoë Ångström",
            "李雷",
        ] {
            assert_eq!(check_full_name(name), Ok(()), "{name}");
        }
    }

    #[test]
    fn a_full_name_cannot_break_the_passwd_line() {
        assert_eq!(
            check_full_name("Alice:0:0"),
            Err(vec![AnswerProblem::BadCharacter])
        );
        assert_eq!(
            check_full_name("Alice, Room 4"),
            Err(vec![AnswerProblem::BadCharacter])
        );
        assert_eq!(
            check_full_name("Alice\nroot"),
            Err(vec![AnswerProblem::ControlCharacter])
        );
        assert_eq!(
            check_full_name(&"a".repeat(129)),
            Err(vec![AnswerProblem::TooLong])
        );
    }

    #[test]
    fn a_login_password_is_any_nonempty_line() {
        assert_eq!(check_login_password("a b:c"), Ok(()));
        assert_eq!(check_login_password(""), Err(vec![AnswerProblem::Empty]));
        assert_eq!(
            check_login_password("one\ntwo"),
            Err(vec![AnswerProblem::ControlCharacter])
        );
    }
}
