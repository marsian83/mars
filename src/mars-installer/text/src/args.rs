use std::path::PathBuf;

const ENGINE_SOCKET: &str = "/run/mars-install/engine.sock";
const DATA_DIR: &str = "/usr/share/mars/installer";

pub(crate) const USAGE: &str = "usage: mars-installer-text [--socket PATH] [--data DIR]";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Options {
    pub(crate) socket: PathBuf,
    pub(crate) data: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}", USAGE)]
pub(crate) struct UsageError;

impl Options {
    pub(crate) fn parse(args: &[String]) -> Result<Self, UsageError> {
        let mut socket = None;
        let mut data = None;
        for pair in args.chunks(2) {
            match pair {
                [flag, value] if flag == "--socket" && socket.is_none() => {
                    socket = Some(PathBuf::from(value));
                }
                [flag, value] if flag == "--data" && data.is_none() => {
                    data = Some(PathBuf::from(value));
                }
                _ => return Err(UsageError),
            }
        }
        Ok(Self {
            socket: socket.unwrap_or_else(|| PathBuf::from(ENGINE_SOCKET)),
            data: data.unwrap_or_else(|| PathBuf::from(DATA_DIR)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn the_socket_defaults_to_the_engine_and_can_point_at_a_fixture() {
        let defaults = Options::parse(&[]).unwrap();
        assert_eq!(defaults.socket, PathBuf::from(ENGINE_SOCKET));
        let fixture = Options::parse(&words("--socket /tmp/fixture.sock")).unwrap();
        assert_eq!(fixture.socket, PathBuf::from("/tmp/fixture.sock"));
        assert_eq!(fixture.data, PathBuf::from(DATA_DIR));
    }

    #[test]
    fn unknown_or_repeated_flags_are_a_usage_error() {
        assert_eq!(Options::parse(&words("--socket")), Err(UsageError));
        assert_eq!(Options::parse(&words("--sock x")), Err(UsageError));
        assert_eq!(Options::parse(&words("--data a --data b")), Err(UsageError));
    }
}
