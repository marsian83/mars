use std::env;
use std::fs;
use std::path::Path;

const PASSWD: &str = "/etc/passwd";
const PASSWD_UNDER_ROOT: &str = "etc/passwd";
const SHELL_VARIABLE: &str = "SHELL";
const REAL_NAME_END: char = ',';

pub struct Accounts {
    users: Vec<(u32, String)>,
    groups: Vec<(u32, String)>,
}

impl Accounts {
    #[must_use]
    pub fn read() -> Accounts {
        Accounts::parse(
            &fs::read_to_string(PASSWD).unwrap_or_default(),
            &fs::read_to_string("/etc/group").unwrap_or_default(),
        )
    }

    #[must_use]
    pub fn parse(passwd: &str, group: &str) -> Accounts {
        Accounts {
            users: names_and_ids(passwd),
            groups: names_and_ids(group),
        }
    }

    #[must_use]
    pub fn user_name(&self, uid: u32) -> Option<&str> {
        name_of(&self.users, uid)
    }

    #[must_use]
    pub fn group_name(&self, gid: u32) -> Option<&str> {
        name_of(&self.groups, gid)
    }
}

#[must_use]
pub fn users_shell() -> Option<String> {
    env::var(SHELL_VARIABLE)
        .ok()
        .filter(|shell| !shell.is_empty())
        .or_else(|| login_shell(rustix::process::getuid().as_raw()))
}

#[must_use]
pub fn login_shell(uid: u32) -> Option<String> {
    let passwd = fs::read_to_string(super::system_root().join(PASSWD_UNDER_ROOT)).ok()?;
    login_shell_in(&passwd, uid).map(String::from)
}

#[must_use]
pub fn shown_name(root: &Path, uid: u32) -> Option<String> {
    shown_name_in(&fs::read_to_string(root.join(PASSWD_UNDER_ROOT)).ok()?, uid)
}

fn shown_name_in(passwd: &str, uid: u32) -> Option<String> {
    passwd.lines().find_map(|line| {
        let fields: Vec<&str> = line.split(':').collect();
        let [login, _, id, _, comment, ..] = fields[..] else {
            return None;
        };
        if id.parse::<u32>().ok()? != uid {
            return None;
        }
        let real_name = comment
            .split(REAL_NAME_END)
            .next()
            .unwrap_or_default()
            .trim();
        let shown = if real_name.is_empty() {
            login
        } else {
            real_name
        };
        Some(shown.to_string())
    })
}

fn login_shell_in(passwd: &str, uid: u32) -> Option<&str> {
    passwd
        .lines()
        .find_map(|line| {
            let fields: Vec<&str> = line.split(':').collect();
            let [_, _, id, _, _, _, shell] = fields[..] else {
                return None;
            };
            id.parse::<u32>().is_ok_and(|id| id == uid).then_some(shell)
        })
        .filter(|shell| !shell.is_empty())
}

fn names_and_ids(table: &str) -> Vec<(u32, String)> {
    table
        .lines()
        .filter_map(|line| {
            let mut fields = line.split(':');
            let name = fields.next()?;
            let id = fields.nth(1)?.parse().ok()?;
            Some((id, name.to_string()))
        })
        .collect()
}

fn name_of(table: &[(u32, String)], id: u32) -> Option<&str> {
    table
        .iter()
        .find(|(known, _)| *known == id)
        .map(|(_, name)| name.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_come_from_the_first_line_with_the_id() {
        let accounts = Accounts::parse(
            "root:x:0:0:root:/root:/bin/bash\nmars:x:1000:1000::/home/mars:/bin/zsh\nbroken\n",
            "root:x:0:\nusers:x:100:mars\n",
        );
        assert_eq!(accounts.user_name(1000), Some("mars"));
        assert_eq!(accounts.user_name(7), None);
        assert_eq!(accounts.group_name(100), Some("users"));
    }

    #[test]
    fn the_shown_name_is_the_real_name_before_the_first_comma_else_the_login() {
        let passwd = "root:x:0:0:root:/root:/bin/bash\n\
                      alice:x:1000:1000:Alice Liddell,,,:/home/alice:/bin/zsh\n\
                      bob:x:1001:1001::/home/bob:/bin/zsh\nbroken:x\n";
        assert_eq!(
            shown_name_in(passwd, 1000).as_deref(),
            Some("Alice Liddell")
        );
        assert_eq!(shown_name_in(passwd, 1001).as_deref(), Some("bob"));
        assert_eq!(shown_name_in(passwd, 1002), None);
    }

    #[test]
    fn the_login_shell_is_the_last_field_of_the_users_line() {
        let passwd = "root:x:0:0:root:/root:/bin/bash\nmars:x:1000:1000::/home/mars:/bin/zsh\n\
                      empty:x:1001:1001::/home/empty:\nbroken:x:1002\n";
        assert_eq!(login_shell_in(passwd, 1000), Some("/bin/zsh"));
        assert_eq!(login_shell_in(passwd, 1001), None);
        assert_eq!(login_shell_in(passwd, 1002), None);
        assert_eq!(login_shell_in(passwd, 7), None);
    }
}
