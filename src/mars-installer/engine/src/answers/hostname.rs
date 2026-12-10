use mars_install_proto::AnswerProblem;

use super::problems::Problems;

const MAX_HOSTNAME_BYTES: usize = 64;
const MAX_LABEL_BYTES: usize = 63;
const RESERVED: [&str; 2] = ["localhost", "localhost.localdomain"];

pub(super) fn check_hostname(name: &str) -> Result<(), Vec<AnswerProblem>> {
    if name.is_empty() {
        return Err(vec![AnswerProblem::Empty]);
    }
    let mut problems = Problems::default();
    if name.len() > MAX_HOSTNAME_BYTES {
        problems.add(AnswerProblem::TooLong);
    }
    for label in name.split('.') {
        check_label(label, &mut problems);
    }
    if RESERVED.contains(&name.to_ascii_lowercase().as_str()) {
        problems.add(AnswerProblem::Reserved);
    }
    problems.into_result()
}

fn check_label(label: &str, problems: &mut Problems) {
    if label.is_empty() {
        problems.add(AnswerProblem::EmptyLabel);
        return;
    }
    if label.len() > MAX_LABEL_BYTES {
        problems.add(AnswerProblem::LabelTooLong);
    }
    if !label
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        problems.add(AnswerProblem::BadCharacter);
    }
    if label.starts_with('-') || label.ends_with('-') {
        problems.add(AnswerProblem::HyphenAtEdge);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc_1123_names_pass() {
        for name in ["alice-laptop", "Bob", "3com", "charlie.home.arpa", "a"] {
            assert_eq!(check_hostname(name), Ok(()), "{name}");
        }
    }

    #[test]
    fn names_outside_rfc_1123_are_refused_with_their_reasons() {
        let cases = [
            ("", vec![AnswerProblem::Empty]),
            ("alice_laptop", vec![AnswerProblem::BadCharacter]),
            ("alice laptop", vec![AnswerProblem::BadCharacter]),
            ("-alice", vec![AnswerProblem::HyphenAtEdge]),
            ("alice-", vec![AnswerProblem::HyphenAtEdge]),
            ("alice..home", vec![AnswerProblem::EmptyLabel]),
            ("alice.", vec![AnswerProblem::EmptyLabel]),
            ("élise", vec![AnswerProblem::BadCharacter]),
            ("localhost", vec![AnswerProblem::Reserved]),
            (&"a".repeat(64), vec![AnswerProblem::LabelTooLong]),
            (
                &format!("{}.{}", "a".repeat(40), "b".repeat(40)),
                vec![AnswerProblem::TooLong],
            ),
        ];
        for (name, problems) in cases {
            assert_eq!(check_hostname(name), Err(problems), "{name}");
        }
    }
}
