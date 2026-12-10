use super::bus::Fault;

const OUT_OF_RANGE: [&str; 2] = ["NotFound", "UnknownObject"];
const WRONG_PASSWORD: [&str; 3] = ["Failed", "Timeout", "InvalidFormat"];
const TIMED_OUT: &str = "Timeout";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JoinResult {
    Joined,
    Stopped,
    NotFound,
    WrongPassword,
    Refused,
    TimedOut,
}

#[must_use]
pub(super) fn join_result(outcome: &Result<(), Fault>, gave_password: bool) -> JoinResult {
    match outcome {
        Ok(()) => JoinResult::Joined,
        Err(Fault::TimedOut) => JoinResult::TimedOut,
        Err(Fault::Lost) => JoinResult::Refused,
        Err(Fault::Named(name)) => named(name, gave_password),
    }
}

fn named(name: &str, gave_password: bool) -> JoinResult {
    if OUT_OF_RANGE.contains(&name) {
        JoinResult::NotFound
    } else if gave_password && WRONG_PASSWORD.contains(&name) {
        JoinResult::WrongPassword
    } else if name == TIMED_OUT {
        JoinResult::TimedOut
    } else {
        JoinResult::Refused
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(name: &str) -> Result<(), Fault> {
        Err(Fault::Named(name.to_owned()))
    }

    #[test]
    fn a_password_iwd_turned_down_reads_as_wrong() {
        assert_eq!(
            join_result(&refused("Failed"), true),
            JoinResult::WrongPassword
        );
        assert_eq!(
            join_result(&refused("Timeout"), true),
            JoinResult::WrongPassword
        );
        assert_eq!(join_result(&refused("Failed"), false), JoinResult::Refused);
    }

    #[test]
    fn range_refusal_and_time_out_stay_apart() {
        assert_eq!(join_result(&Ok(()), false), JoinResult::Joined);
        assert_eq!(
            join_result(&refused("NotFound"), true),
            JoinResult::NotFound
        );
        assert_eq!(
            join_result(&refused("UnknownObject"), false),
            JoinResult::NotFound
        );
        assert_eq!(
            join_result(&refused("NotSupported"), true),
            JoinResult::Refused
        );
        assert_eq!(join_result(&refused("Aborted"), true), JoinResult::Refused);
        assert_eq!(
            join_result(&refused("Timeout"), false),
            JoinResult::TimedOut
        );
        assert_eq!(
            join_result(&Err(Fault::TimedOut), true),
            JoinResult::TimedOut
        );
        assert_eq!(join_result(&Err(Fault::Lost), false), JoinResult::Refused);
    }
}
