use std::path::PathBuf;

pub const USAGE: &str = "usage:
  mars-installd serve
  mars-installd scan
  mars-installd --fixture FILE --socket PATH
  mars-installd verify-medium MEDIUM_DIR OUT_DIR
  mars-installd calibrate-luks OUT_DIR
  mars-installd probe-hardware STORE_DIR OUT_DIR";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invocation {
    Serve,
    Scan,
    Fixture { fixture: PathBuf, socket: PathBuf },
    VerifyMedium { medium: PathBuf, out: PathBuf },
    CalibrateLuks { out: PathBuf },
    ProbeHardware { store: PathBuf, out: PathBuf },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}", USAGE)]
pub struct UsageError;

impl Invocation {
    pub fn parse(args: &[String]) -> Result<Self, UsageError> {
        let words: Vec<&str> = args.iter().map(String::as_str).collect();
        match words.as_slice() {
            ["serve"] => Ok(Self::Serve),
            ["scan"] => Ok(Self::Scan),
            ["verify-medium", medium, out] => Ok(Self::VerifyMedium {
                medium: PathBuf::from(*medium),
                out: PathBuf::from(*out),
            }),
            ["calibrate-luks", out] => Ok(Self::CalibrateLuks {
                out: PathBuf::from(*out),
            }),
            ["probe-hardware", store, out] => Ok(Self::ProbeHardware {
                store: PathBuf::from(*store),
                out: PathBuf::from(*out),
            }),
            _ => parse_fixture(&words),
        }
    }
}

fn parse_fixture(words: &[&str]) -> Result<Invocation, UsageError> {
    let mut fixture = None;
    let mut socket = None;
    for pair in words.chunks(2) {
        match pair {
            ["--fixture", value] if fixture.is_none() => fixture = Some(PathBuf::from(*value)),
            ["--socket", value] if socket.is_none() => socket = Some(PathBuf::from(*value)),
            _ => return Err(UsageError),
        }
    }
    match (fixture, socket) {
        (Some(fixture), Some(socket)) => Ok(Invocation::Fixture { fixture, socket }),
        _ => Err(UsageError),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(words: &[&str]) -> Result<Invocation, UsageError> {
        let args: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
        Invocation::parse(&args)
    }

    #[test]
    fn each_subcommand_takes_its_own_arguments() {
        assert_eq!(parse(&["serve"]), Ok(Invocation::Serve));
        assert_eq!(parse(&["scan"]), Ok(Invocation::Scan));
        assert_eq!(
            parse(&[
                "verify-medium",
                "/run/mars/medium",
                "/run/mars-install/medium"
            ]),
            Ok(Invocation::VerifyMedium {
                medium: "/run/mars/medium".into(),
                out: "/run/mars-install/medium".into(),
            })
        );
        assert_eq!(
            parse(&["calibrate-luks", "/run/mars-install/luks"]),
            Ok(Invocation::CalibrateLuks {
                out: "/run/mars-install/luks".into()
            })
        );
        assert_eq!(
            parse(&[
                "probe-hardware",
                "/run/mars/medium/store",
                "/run/mars-install/hw"
            ]),
            Ok(Invocation::ProbeHardware {
                store: "/run/mars/medium/store".into(),
                out: "/run/mars-install/hw".into(),
            })
        );
    }

    #[test]
    fn fixture_flags_come_in_either_order() {
        let expected = Ok(Invocation::Fixture {
            fixture: "blank.json".into(),
            socket: "/tmp/engine.sock".into(),
        });
        assert_eq!(
            parse(&["--fixture", "blank.json", "--socket", "/tmp/engine.sock"]),
            expected
        );
        assert_eq!(
            parse(&["--socket", "/tmp/engine.sock", "--fixture", "blank.json"]),
            expected
        );
    }

    #[test]
    fn anything_else_is_a_usage_error() {
        let cases: [&[&str]; 8] = [
            &[],
            &["serve", "extra"],
            &["calibrate-luks"],
            &["verify-medium", "/only-one"],
            &["--fixture", "blank.json"],
            &["--fixture", "a.json", "--fixture", "b.json"],
            &["--fixture", "a.json", "--socket"],
            &["--colour", "red"],
        ];
        for words in cases {
            assert_eq!(parse(words), Err(UsageError), "{words:?}");
        }
    }
}
