use std::fmt;

#[derive(Debug)]
pub(crate) struct Refused(pub &'static str);

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Refused {}

#[derive(Debug)]
pub(crate) struct Declined(pub String);

impl fmt::Display for Declined {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Declined {}

pub(super) fn refusal(said: &str) -> Option<Refused> {
    if said.contains("not enabled for IMAP") {
        Some(Refused(
            "IMAP is off for this account: turn it on in Gmail's settings, under Forwarding and POP/IMAP.",
        ))
    } else if said.contains("Application-specific password required") {
        Some(Refused(
            "Google wants an app password here, not the account's own password.",
        ))
    } else if said.contains("[AUTHENTICATIONFAILED]") {
        Some(Refused(
            "Google didn't accept that address and app password.",
        ))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{Refused, refusal};

    #[test]
    fn only_a_wrong_login_is_refused_and_says_what_to_change() {
        let Some(Refused(said)) = refusal("[ALERT] Your account is not enabled for IMAP use.")
        else {
            panic!()
        };
        assert!(said.starts_with("IMAP is off"));
        let Some(Refused(said)) =
            refusal("[ALERT] Application-specific password required: https://support.google.com/")
        else {
            panic!()
        };
        assert!(said.contains("app password"));
        let Some(Refused(said)) = refusal("[AUTHENTICATIONFAILED] Invalid credentials (Failure)")
        else {
            panic!()
        };
        assert!(said.starts_with("Google didn't accept"));
        assert!(refusal("[UNAVAILABLE] Temporary System Error").is_none());
        assert!(refusal("[ALERT] Too many simultaneous connections. (Failure)").is_none());
    }
}
