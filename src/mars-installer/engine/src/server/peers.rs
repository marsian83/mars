use std::collections::BTreeSet;

const ROOT: u32 = 0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllowedPeers {
    uids: BTreeSet<u32>,
    gids: BTreeSet<u32>,
}

impl AllowedPeers {
    #[must_use]
    pub fn only(uid: u32) -> Self {
        Self {
            uids: BTreeSet::from([uid]),
            gids: BTreeSet::new(),
        }
    }

    #[must_use]
    pub fn root_and_group(group: &str, group_file: &str, passwd_file: &str) -> Option<Self> {
        let (gid, members) = group_file
            .lines()
            .find_map(|line| group_entry(line, group))?;
        let mut uids: BTreeSet<u32> = passwd_file
            .lines()
            .filter_map(user_entry)
            .filter(|(name, _)| members.contains(name))
            .map(|(_, uid)| uid)
            .collect();
        uids.insert(ROOT);
        Some(Self {
            uids,
            gids: BTreeSet::from([gid]),
        })
    }

    #[must_use]
    pub fn admits(&self, uid: u32, gid: u32) -> bool {
        self.uids.contains(&uid) || self.gids.contains(&gid)
    }

    #[must_use]
    pub fn group(&self) -> Option<u32> {
        self.gids.first().copied()
    }
}

fn group_entry<'file>(line: &'file str, group: &str) -> Option<(u32, Vec<&'file str>)> {
    let mut fields = line.split(':');
    if fields.next()? != group {
        return None;
    }
    let gid = fields.nth(1)?.parse().ok()?;
    let members = fields
        .next()
        .unwrap_or_default()
        .split(',')
        .filter(|member| !member.is_empty())
        .collect();
    Some((gid, members))
}

fn user_entry(line: &str) -> Option<(&str, u32)> {
    let mut fields = line.split(':');
    let name = fields.next()?;
    let uid = fields.nth(1)?.parse().ok()?;
    Some((name, uid))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GROUP: &str = "root:x:0:root\nwheel:x:998:alice\nmars-live:x:973:alice,bob\n";
    const PASSWD: &str = "root:x:0:0::/root:/bin/bash\nalice:x:1000:1000::/home/alice:/bin/zsh\nbob:x:1001:1001::/home/bob:/bin/zsh\ncharlie:x:1002:1002::/home/charlie:/bin/zsh\n";

    #[test]
    fn root_members_and_the_group_itself_are_admitted() {
        let peers = AllowedPeers::root_and_group("mars-live", GROUP, PASSWD).unwrap();
        assert!(peers.admits(0, 0));
        assert!(peers.admits(1000, 1000));
        assert!(peers.admits(1001, 1001));
        assert!(peers.admits(1234, 973));
        assert!(!peers.admits(1002, 1002));
        assert_eq!(peers.group(), Some(973));
    }

    #[test]
    fn a_missing_group_admits_nobody_rather_than_everybody() {
        assert_eq!(
            AllowedPeers::root_and_group("mars-live", "root:x:0:\n", PASSWD),
            None
        );
    }

    #[test]
    fn a_fixture_admits_only_the_user_who_started_it() {
        let peers = AllowedPeers::only(1000);
        assert!(peers.admits(1000, 1000));
        assert!(!peers.admits(0, 0));
        assert_eq!(peers.group(), None);
    }
}
