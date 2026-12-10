use mars_install_proto::AnswerProblem;

use super::problems::Problems;

pub(super) const MAX_USERNAME_CHARS: usize = 32;
const RESERVED_PREFIX: &str = "systemd-";
const RESERVED: [&str; 61] = [
    "adm",
    "admin",
    "administrator",
    "alpm",
    "audio",
    "avahi",
    "bin",
    "colord",
    "daemon",
    "dbus",
    "dialout",
    "disk",
    "floppy",
    "ftp",
    "games",
    "git",
    "guest",
    "halt",
    "http",
    "input",
    "kmem",
    "kvm",
    "list",
    "locate",
    "lock",
    "log",
    "lp",
    "mail",
    "man",
    "mars",
    "mars-live",
    "mem",
    "network",
    "nobody",
    "nogroup",
    "operator",
    "optical",
    "polkitd",
    "power",
    "proxy",
    "render",
    "rfkill",
    "root",
    "rtkit",
    "scanner",
    "sgx",
    "shadow",
    "shutdown",
    "smmsp",
    "storage",
    "sudo",
    "sync",
    "sys",
    "tape",
    "tty",
    "users",
    "utmp",
    "uucp",
    "uuidd",
    "video",
    "wheel",
];

pub(super) fn check_username(name: &str) -> Result<(), Vec<AnswerProblem>> {
    let mut problems = Problems::default();
    let Some(first) = name.chars().next() else {
        return Err(vec![AnswerProblem::Empty]);
    };
    if name.chars().count() > MAX_USERNAME_CHARS {
        problems.add(AnswerProblem::TooLong);
    }
    if !(first.is_ascii_lowercase() || first == '_') {
        problems.add(AnswerProblem::BadFirstCharacter);
    }
    if !name.chars().all(is_username_character) {
        problems.add(AnswerProblem::BadCharacter);
    }
    if RESERVED.contains(&name) || name.starts_with(RESERVED_PREFIX) {
        problems.add(AnswerProblem::Reserved);
    }
    problems.into_result()
}

fn is_username_character(character: char) -> bool {
    character.is_ascii_lowercase() || character.is_ascii_digit() || matches!(character, '_' | '-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_names_pass() {
        for name in ["alice", "bob_2", "charlie-b", "_build", "a"] {
            assert_eq!(check_username(name), Ok(()), "{name}");
        }
    }

    #[test]
    fn names_useradd_would_refuse_are_refused_with_their_reasons() {
        let cases = [
            ("", vec![AnswerProblem::Empty]),
            (
                "Alice",
                vec![
                    AnswerProblem::BadFirstCharacter,
                    AnswerProblem::BadCharacter,
                ],
            ),
            ("2alice", vec![AnswerProblem::BadFirstCharacter]),
            ("-alice", vec![AnswerProblem::BadFirstCharacter]),
            ("al ice", vec![AnswerProblem::BadCharacter]),
            ("alice$", vec![AnswerProblem::BadCharacter]),
            ("al.ice", vec![AnswerProblem::BadCharacter]),
            (
                "élise",
                vec![
                    AnswerProblem::BadFirstCharacter,
                    AnswerProblem::BadCharacter,
                ],
            ),
            (&"a".repeat(33), vec![AnswerProblem::TooLong]),
        ];
        for (name, problems) in cases {
            assert_eq!(check_username(name), Err(problems), "{name}");
        }
        assert_eq!(check_username(&"a".repeat(32)), Ok(()));
    }

    #[test]
    fn system_names_are_reserved() {
        for name in ["root", "nobody", "mars-live", "systemd-journal", "wheel"] {
            assert_eq!(
                check_username(name),
                Err(vec![AnswerProblem::Reserved]),
                "{name}"
            );
        }
    }
}
