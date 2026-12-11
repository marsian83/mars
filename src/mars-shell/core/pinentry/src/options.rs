const OWNER: &str = "owner";

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum OptionSet {
    Owner(Option<u32>),
    Unused,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct NoOptionName;

pub(crate) fn parse(argument: &str, my_uid: u32) -> Result<OptionSet, NoOptionName> {
    let argument = argument.trim();
    let name_end = argument
        .find(|c: char| c == '=' || c.is_whitespace())
        .unwrap_or(argument.len());
    let (name, rest) = argument.split_at(name_end);
    if name.is_empty() {
        return Err(NoOptionName);
    }
    if name.strip_prefix("--").unwrap_or(name) != OWNER {
        return Ok(OptionSet::Unused);
    }
    let value = rest.trim_start();
    let value = value.strip_prefix('=').unwrap_or(value).trim_start();
    Ok(OptionSet::Owner(owner_pid(value, my_uid)))
}

fn owner_pid(value: &str, my_uid: u32) -> Option<u32> {
    let (pid, uid_and_host) = value.split_once('/')?;
    let uid = uid_and_host.split_whitespace().next()?;
    (plain_number(uid)? == my_uid).then(|| plain_number(pid))?
}

fn plain_number(digits: &str) -> Option<u32> {
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: u32 = 1000;

    #[test]
    fn owner_names_the_process_gnupg_works_for() {
        for argument in [
            "owner=4242/1000 laptop",
            "owner = 4242/1000 laptop",
            "owner 4242/1000",
            "--owner=4242/1000 laptop",
        ] {
            assert_eq!(parse(argument, ME), Ok(OptionSet::Owner(Some(4242))));
        }
    }

    #[test]
    fn owner_of_another_user_or_without_a_plain_number_is_nobody() {
        for argument in [
            "owner=4242/1001 laptop",
            "owner=4242/-1 laptop",
            "owner=+4242/1000 laptop",
            "owner=/1000 laptop",
            "owner=4242",
            "owner=99999999999/1000",
            "owner",
        ] {
            assert_eq!(parse(argument, ME), Ok(OptionSet::Owner(None)));
        }
    }

    #[test]
    fn other_options_are_accepted_and_a_missing_name_is_not() {
        assert_eq!(parse("grab", ME), Ok(OptionSet::Unused));
        assert_eq!(parse("ttyname=/dev/pts/1", ME), Ok(OptionSet::Unused));
        assert_eq!(parse("", ME), Err(NoOptionName));
        assert_eq!(parse("=owner", ME), Err(NoOptionName));
    }
}
