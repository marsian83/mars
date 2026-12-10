use mars_install_proto::Secret;

use super::entries::Owner;

const LONGEST_USERNAME: usize = 32;
const PASSWD_FIELDS: usize = 7;
pub const LOGIN_SHELL: &str = "/usr/bin/zsh";
pub const GROUPS: &str = "wheel,input";
pub const LIVE_USER: &str = "mars";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub username: String,
    pub full_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasswdEntry {
    pub owner: Owner,
    pub home: String,
    pub shell: String,
}

impl Account {
    #[must_use]
    pub fn is_well_formed(&self) -> bool {
        let mut characters = self.username.chars();
        let starts_well = characters
            .next()
            .is_some_and(|first| first.is_ascii_lowercase() || first == '_');
        starts_well
            && self.username.len() <= LONGEST_USERNAME
            && characters.all(|character| {
                character.is_ascii_lowercase()
                    || character.is_ascii_digit()
                    || character == '_'
                    || character == '-'
            })
            && self
                .full_name
                .chars()
                .all(|character| !character.is_control() && character != ':')
    }

    #[must_use]
    pub fn home(&self) -> String {
        format!("/home/{}", self.username)
    }

    #[must_use]
    pub fn chpasswd_input(&self, password: &Secret) -> Option<Secret> {
        let typed = password.expose();
        if typed.is_empty() || typed.contains(['\n', '\r', '\0']) {
            return None;
        }
        let mut line = String::with_capacity(self.username.len() + typed.len() + 2);
        line.push_str(&self.username);
        line.push(':');
        line.push_str(typed);
        line.push('\n');
        Some(Secret::new(line))
    }

    #[must_use]
    pub fn entry_in(&self, passwd: &str) -> Option<PasswdEntry> {
        entry_named(passwd, &self.username)
    }
}

#[must_use]
pub fn names(file: &str, name: &str) -> bool {
    file.lines()
        .any(|line| line.split_once(':').is_some_and(|(named, _)| named == name))
}

#[must_use]
pub fn entry_named(passwd: &str, name: &str) -> Option<PasswdEntry> {
    let mut matching = passwd
        .lines()
        .filter(|line| line.split_once(':').is_some_and(|(named, _)| named == name));
    let line = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    let fields: Vec<&str> = line.split(':').collect();
    if fields.len() != PASSWD_FIELDS {
        return None;
    }
    Some(PasswdEntry {
        owner: Owner {
            uid: fields[2].parse().ok()?,
            gid: fields[3].parse().ok()?,
        },
        home: fields[5].to_owned(),
        shell: fields[6].to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alice() -> Account {
        Account {
            username: "alice".to_owned(),
            full_name: "Alice Example".to_owned(),
        }
    }

    #[test]
    fn usernames_follow_the_shadow_rules() {
        assert!(alice().is_well_formed());
        for bad in ["", "Alice", "1alice", "al ice", "al:ice", &"a".repeat(33)] {
            let account = Account {
                username: bad.to_owned(),
                full_name: String::new(),
            };
            assert!(!account.is_well_formed(), "{bad}");
        }
        let account = Account {
            username: "alice".to_owned(),
            full_name: "Alice\nroot::0:0".to_owned(),
        };
        assert!(!account.is_well_formed());
    }

    #[test]
    fn the_password_line_can_not_carry_a_second_line() {
        let line = alice().chpasswd_input(&Secret::new("p:ss word".to_owned()));
        assert_eq!(line.unwrap().expose(), "alice:p:ss word\n");
        let injected = Secret::new("x\nroot:x".to_owned());
        assert!(alice().chpasswd_input(&injected).is_none());
        assert!(
            alice()
                .chpasswd_input(&Secret::new(String::new()))
                .is_none()
        );
    }

    #[test]
    fn finds_exactly_one_passwd_entry() {
        let passwd =
            "root:x:0:0::/root:/usr/bin/bash\nalice:x:1000:1000:Alice:/home/alice:/usr/bin/zsh\n";
        assert_eq!(
            alice().entry_in(passwd),
            Some(PasswdEntry {
                owner: Owner {
                    uid: 1000,
                    gid: 1000
                },
                home: "/home/alice".to_owned(),
                shell: "/usr/bin/zsh".to_owned(),
            })
        );
        let twice = format!("{passwd}alice:x:1001:1001::/home/alice:/usr/bin/zsh\n");
        assert_eq!(alice().entry_in(&twice), None);
        assert_eq!(
            alice().entry_in("alicia:x:1:1::/home/alicia:/bin/sh\n"),
            None
        );
    }
}
