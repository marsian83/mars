use crate::mailbox::CmdError;

const SCHEMES: &[&str] = &["smb", "sftp", "ftp", "dav", "davs", "nfs", "afp"];
const SCHEME_END: &str = "://";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Address {
    text: String,
    server: String,
}

fn scheme_and_rest(text: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = text.split_once(SCHEME_END)?;
    SCHEMES
        .contains(&scheme.to_ascii_lowercase().as_str())
        .then_some((scheme, rest))
}

#[must_use]
pub(crate) fn is_share_address(text: &str) -> bool {
    Address::parse(text).is_ok()
}

fn host_of(authority: &str) -> &str {
    let host_and_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    if let Some(bracketed) = host_and_port.strip_prefix('[') {
        return bracketed
            .split_once(']')
            .map_or(bracketed, |(host, _)| host);
    }
    host_and_port
        .split_once(':')
        .map_or(host_and_port, |(host, _)| host)
}

impl Address {
    pub(super) fn parse(typed: &str) -> Result<Address, CmdError> {
        let text = typed.trim();
        let Some((_, rest)) = scheme_and_rest(text) else {
            return Err(CmdError::bad_request(format!(
                "a server address starts with one of {}{SCHEME_END}",
                SCHEMES.join("://, ")
            )));
        };
        let authority = rest
            .split_once('/')
            .map_or(rest, |(authority, _)| authority);
        let has_password = authority
            .rsplit_once('@')
            .is_some_and(|(user, _)| user.contains(':'));
        if has_password {
            return Err(CmdError::bad_request(
                "leave the password out of the address: it is asked for when needed".into(),
            ));
        }
        let server = host_of(authority);
        if server.is_empty() {
            return Err(CmdError::bad_request(format!("{text} names no server")));
        }
        Ok(Address {
            server: server.to_string(),
            text: text.to_string(),
        })
    }

    #[must_use]
    pub(super) fn as_str(&self) -> &str {
        &self.text
    }

    #[must_use]
    pub(super) fn server(&self) -> &str {
        &self.server
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(text: &str) -> String {
        Address::parse(text).unwrap().server().to_string()
    }

    #[test]
    fn names_the_server_of_an_address() {
        assert_eq!(server("sftp://me@box/home/me"), "box");
        assert_eq!(server(" smb://nas/photos "), "nas");
        assert_eq!(server("sftp://box:2222"), "box");
        assert_eq!(server("dav://[fe80::1]:8080/x"), "fe80::1");
        assert_eq!(server("SFTP://Box"), "Box");
    }

    #[test]
    fn refuses_what_is_no_share_address() {
        for bad in [
            "file:///",
            "-a",
            "nas/photos",
            "mtp://phone",
            "sftp://",
            "sftp://me@/x",
        ] {
            let refused = Address::parse(bad).unwrap_err();
            assert_eq!(refused.code, "bad_request", "{bad}");
        }
    }

    #[test]
    fn keeps_a_password_out_of_the_address() {
        let refused = Address::parse("sftp://me:secret@box/").unwrap_err();
        assert!(refused.msg.contains("password"));
        assert!(Address::parse("sftp://me@box/a:b").is_ok());
    }

    #[test]
    fn tells_a_typed_address_from_a_path() {
        assert!(is_share_address("sftp://box"));
        assert!(!is_share_address("smb://"));
        assert!(!is_share_address("~/sftp://box"));
        assert!(!is_share_address("/srv"));
    }
}
