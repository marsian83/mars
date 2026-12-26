use std::fs;
use std::ops::Range;
use std::path::Path;

pub const PEOPLE_UIDS: Range<u32> = 1000..60000;
const PASSWD: &str = "etc/passwd";
const LONGEST_NAME: usize = 32;
const NO_SIGN_IN: [&str; 2] = ["nologin", "false"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub name: String,
    pub uid: u32,
}

#[must_use]
pub fn signs_in(name: &str, uid: u32, shell: &str) -> bool {
    let program = shell.rsplit('/').next().unwrap_or_default();
    names_a_desktop(name) && PEOPLE_UIDS.contains(&uid) && !NO_SIGN_IN.contains(&program)
}

#[must_use]
pub fn who_can_sign_in(root: &Path) -> Vec<Person> {
    listed_in(&fs::read_to_string(root.join(PASSWD)).unwrap_or_default())
}

fn names_a_desktop(name: &str) -> bool {
    name.len() <= LONGEST_NAME
        && name.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_')
        && name
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || "_.-".contains(letter))
}

fn listed_in(passwd: &str) -> Vec<Person> {
    passwd.lines().filter_map(person_on).collect()
}

fn person_on(line: &str) -> Option<Person> {
    let fields: Vec<&str> = line.split(':').collect();
    let [name, _, uid, _, _, _, shell] = fields[..] else {
        return None;
    };
    let uid = uid.parse().ok()?;
    signs_in(name, uid, shell).then(|| Person {
        name: name.into(),
        uid,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_accounts_a_person_can_sign_in_to_are_people() {
        let passwd = "root:x:0:0::/root:/bin/bash\nalice:x:1000:1000::/home/alice:/usr/bin/zsh\n\
                      nobody:x:65534:65534::/:/usr/bin/nologin\nbroken:x\n\
                      build:x:1009:1009::/srv/build:/usr/bin/nologin\n\
                      bob:x:1001:1001::/home/bob:/usr/bin/bash\n";
        let listed: Vec<(String, u32)> = listed_in(passwd)
            .into_iter()
            .map(|person| (person.name, person.uid))
            .collect();
        assert_eq!(listed, [("alice".into(), 1000), ("bob".into(), 1001)]);
    }

    #[test]
    fn a_name_that_cannot_name_a_desktop_signs_in_to_none() {
        for (name, signs) in [
            ("john.doe", true),
            ("_svc", true),
            ("Carol", true),
            ("", false),
            (".hidden", false),
            ("-x", false),
            ("a/b", false),
            ("CORP\\bob", false),
            ("zoë", false),
        ] {
            assert_eq!(signs_in(name, 1001, "/usr/bin/zsh"), signs, "{name}");
        }
    }
}
