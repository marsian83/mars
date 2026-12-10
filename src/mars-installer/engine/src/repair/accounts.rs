use std::collections::BTreeSet;
use std::ops::RangeInclusive;

const HUMAN_IDS: RangeInclusive<u32> = 1000..=59_999;
const GROUP_MEMBERS: usize = 3;
const GSHADOW_MEMBERS: usize = 3;
const ID_FIELD: usize = 2;

pub struct AccountFiles {
    pub passwd: String,
    pub shadow: String,
    pub group: String,
    pub gshadow: String,
}

#[must_use]
pub fn merged(image: &AccountFiles, old: &AccountFiles) -> AccountFiles {
    let image_humans = with_human_ids(&image.passwd);
    let humans = with_human_ids(&old.passwd);
    let image_human_groups = with_human_ids(&image.group);
    let human_groups = with_human_ids(&old.group);
    AccountFiles {
        passwd: kept_and_carried(&image.passwd, &image_humans, &old.passwd, &humans),
        shadow: kept_and_carried(&image.shadow, &image_humans, &old.shadow, &humans),
        group: groups_merged(
            &image.group,
            &image_human_groups,
            &old.group,
            &human_groups,
            &humans,
            GROUP_MEMBERS,
        ),
        gshadow: groups_merged(
            &image.gshadow,
            &image_human_groups,
            &old.gshadow,
            &human_groups,
            &humans,
            GSHADOW_MEMBERS,
        ),
    }
}

fn name_of(line: &str) -> &str {
    line.split(':').next().unwrap_or_default()
}

fn entries(file: &str) -> impl Iterator<Item = &str> {
    file.lines().filter(|line| !line.trim().is_empty())
}

fn with_human_ids(file: &str) -> BTreeSet<String> {
    entries(file)
        .filter(|line| {
            line.split(':')
                .nth(ID_FIELD)
                .and_then(|id| id.parse::<u32>().ok())
                .is_some_and(|id| HUMAN_IDS.contains(&id))
        })
        .map(|line| name_of(line).to_owned())
        .collect()
}

fn kept_and_carried(
    image: &str,
    image_humans: &BTreeSet<String>,
    old: &str,
    humans: &BTreeSet<String>,
) -> String {
    let kept = entries(image).filter(|line| {
        let name = name_of(line);
        !image_humans.contains(name) && !humans.contains(name)
    });
    let carried = entries(old).filter(|line| humans.contains(name_of(line)));
    lines(kept.chain(carried).map(str::to_owned))
}

#[expect(
    clippy::too_many_arguments,
    reason = "each argument is a separate input of one call and no subset of them is passed around together"
)]
fn groups_merged(
    image: &str,
    image_human_groups: &BTreeSet<String>,
    old: &str,
    human_groups: &BTreeSet<String>,
    humans: &BTreeSet<String>,
    members_field: usize,
) -> String {
    let kept = entries(image)
        .filter(|line| {
            let name = name_of(line);
            !image_human_groups.contains(name) && !human_groups.contains(name)
        })
        .map(|line| {
            let old_line = entries(old).find(|old_line| name_of(old_line) == name_of(line));
            with_members_carried(line, old_line, humans, members_field)
        });
    let carried = entries(old)
        .filter(|line| human_groups.contains(name_of(line)))
        .map(str::to_owned);
    lines(kept.chain(carried))
}

fn with_members_carried(
    line: &str,
    old_line: Option<&str>,
    humans: &BTreeSet<String>,
    members_field: usize,
) -> String {
    let mut fields: Vec<String> = line.split(':').map(str::to_owned).collect();
    let Some(members) = fields.get_mut(members_field) else {
        return line.to_owned();
    };
    let mut merged: Vec<String> = members
        .split(',')
        .filter(|member| !member.is_empty())
        .map(str::to_owned)
        .collect();
    let old_members = old_line
        .and_then(|old_line| old_line.split(':').nth(members_field))
        .unwrap_or_default();
    for member in old_members.split(',') {
        if humans.contains(member) && !merged.iter().any(|kept| kept == member) {
            merged.push(member.to_owned());
        }
    }
    *members = merged.join(",");
    fields.join(":")
}

fn lines(entries: impl Iterator<Item = String>) -> String {
    let mut file = String::new();
    for entry in entries {
        file.push_str(&entry);
        file.push('\n');
    }
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(passwd: &str, shadow: &str, group: &str, gshadow: &str) -> AccountFiles {
        AccountFiles {
            passwd: passwd.to_owned(),
            shadow: shadow.to_owned(),
            group: group.to_owned(),
            gshadow: gshadow.to_owned(),
        }
    }

    fn image() -> AccountFiles {
        files(
            "root:x:0:0::/root:/bin/bash\npolkitd:x:102:102::/:/usr/bin/nologin\nmars:x:1000:1000::/home/mars:/bin/zsh\n",
            "root:*:20000::::::\npolkitd:!*:20000::::::\nmars:!:20000::::::\n",
            "root:x:0:root\nwheel:x:998:\nvideo:x:985:\npolkitd:x:102:\nmars:x:1000:\n",
            "root:::root\nwheel:!*::\nvideo:!*::\npolkitd:!*::\nmars:!::\n",
        )
    }

    fn old() -> AccountFiles {
        files(
            "root:x:0:0::/root:/bin/bash\nalice:x:1000:1000:Alice:/home/alice:/bin/zsh\nbob:x:1001:1001:Bob:/home/bob:/bin/zsh\nold-daemon:x:120:120::/:/usr/bin/nologin\n",
            "root:$6$root:20000::::::\nalice:$6$alice:20100:0:99999:7:::\nbob:$6$bob:20100:0:99999:7:::\nold-daemon:!*:20000::::::\n",
            "root:x:0:root\nwheel:x:998:alice\nvideo:x:985:alice,bob,old-daemon\nalice:x:1000:\nbob:x:1001:\nold-daemon:x:120:\n",
            "root:::root\nwheel:!*::alice\nvideo:!*::alice,bob\nalice:!::\nbob:!::\nold-daemon:!*::\n",
        )
    }

    #[test]
    fn the_image_keeps_its_system_accounts_and_the_people_come_along() {
        let merged = merged(&image(), &old());
        assert_eq!(
            merged.passwd,
            "root:x:0:0::/root:/bin/bash\npolkitd:x:102:102::/:/usr/bin/nologin\nalice:x:1000:1000:Alice:/home/alice:/bin/zsh\nbob:x:1001:1001:Bob:/home/bob:/bin/zsh\n"
        );
        assert_eq!(
            merged.shadow,
            "root:*:20000::::::\npolkitd:!*:20000::::::\nalice:$6$alice:20100:0:99999:7:::\nbob:$6$bob:20100:0:99999:7:::\n"
        );
    }

    #[test]
    fn people_keep_their_groups_and_their_seats_in_system_groups() {
        let merged = merged(&image(), &old());
        assert_eq!(
            merged.group,
            "root:x:0:root\nwheel:x:998:alice\nvideo:x:985:alice,bob\npolkitd:x:102:\nalice:x:1000:\nbob:x:1001:\n"
        );
        assert_eq!(
            merged.gshadow,
            "root:::root\nwheel:!*::alice\nvideo:!*::alice,bob\npolkitd:!*::\nalice:!::\nbob:!::\n"
        );
    }
}
