use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use super::username::MAX_USERNAME_CHARS;
use super::username::check_username;

const HOSTNAME_SUFFIX: &str = "-mars";
const HOSTNAME_WITHOUT_USERNAME: &str = "mars";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestedNames {
    pub username: String,
    pub hostname: String,
}

#[must_use]
pub fn suggested_names(full_name: &str) -> SuggestedNames {
    let username = suggested_username(full_name);
    let hostname = if username.is_empty() {
        HOSTNAME_WITHOUT_USERNAME.to_owned()
    } else {
        format!("{username}{HOSTNAME_SUFFIX}")
    };
    SuggestedNames { username, hostname }
}

fn suggested_username(full_name: &str) -> String {
    let folded: String = full_name
        .nfkd()
        .filter(|character| !is_combining_mark(*character))
        .flat_map(char::to_lowercase)
        .filter(|character| matches!(character, 'a'..='z' | '0'..='9' | '-'))
        .collect();
    let username: String = folded
        .trim_start_matches(|character: char| !character.is_ascii_lowercase())
        .chars()
        .take(MAX_USERNAME_CHARS)
        .collect();
    if check_username(&username).is_ok() {
        username
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::answers::hostname::check_hostname;

    fn names(username: &str, hostname: &str) -> SuggestedNames {
        SuggestedNames {
            username: username.to_owned(),
            hostname: hostname.to_owned(),
        }
    }

    #[test]
    fn a_full_name_folds_to_lowercase_ascii_without_marks() {
        assert_eq!(
            suggested_names("Élise Dupré-Ünal"),
            names("elisedupre-unal", "elisedupre-unal-mars")
        );
        assert_eq!(suggested_names("Ｂｏｂ ２"), names("bob2", "bob2-mars"));
    }

    #[test]
    fn a_username_starts_with_a_letter_and_stops_at_its_limit() {
        assert_eq!(
            suggested_names("2 Charlie"),
            names("charlie", "charlie-mars")
        );
        let long = suggested_names(&"a".repeat(40));
        assert_eq!(long.username.len(), MAX_USERNAME_CHARS);
        assert_eq!(check_hostname(&long.hostname), Ok(()));
    }

    #[test]
    fn nothing_usable_or_a_reserved_name_suggests_no_username() {
        for full_name in ["", "李小龍", "Root", "Mars"] {
            assert_eq!(suggested_names(full_name), names("", "mars"), "{full_name}");
        }
    }

    #[test]
    fn every_suggested_hostname_passes_the_hostname_check() {
        for full_name in ["Alice Example", "Élise", "-Bob-", "李小龍", "Root"] {
            assert_eq!(check_hostname(&suggested_names(full_name).hostname), Ok(()));
        }
    }
}
