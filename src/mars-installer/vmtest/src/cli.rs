use anyhow::Context;

const USAGE: &str = "usage:
  mars-vmtest list
  mars-vmtest run [--tier N] [--keep-disks] [NAME...]
  mars-vmtest fixtures [NAME...]";
const DEFAULT_TIER: u8 = 2;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Invocation {
    List,
    Run {
        tier: u8,
        keep: KeepDisks,
        names: Vec<String>,
    },
    Fixtures {
        names: Vec<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeepDisks {
    OnFailure,
    Always,
}

impl Invocation {
    pub(crate) fn parse(args: &[String]) -> anyhow::Result<Self> {
        let Some((command, rest)) = args.split_first() else {
            anyhow::bail!(USAGE)
        };
        match command.as_str() {
            "list" if rest.is_empty() => Ok(Self::List),
            "run" => parse_run(rest),
            "fixtures" => Ok(Self::Fixtures {
                names: rest.to_vec(),
            }),
            _ => anyhow::bail!(USAGE),
        }
    }
}

fn parse_run(mut rest: &[String]) -> anyhow::Result<Invocation> {
    let mut tier = DEFAULT_TIER;
    let mut keep = KeepDisks::OnFailure;
    loop {
        match rest {
            [flag, value, after @ ..] if flag == "--tier" => {
                tier = value.parse().with_context(|| format!("--tier {value}"))?;
                rest = after;
            }
            [flag, after @ ..] if flag == "--keep-disks" => {
                keep = KeepDisks::Always;
                rest = after;
            }
            [flag, ..] if flag.starts_with("--") => anyhow::bail!(USAGE),
            names => {
                return Ok(Invocation::Run {
                    tier,
                    keep,
                    names: names.to_vec(),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn run_takes_a_tier_and_names() {
        assert_eq!(
            Invocation::parse(&words("run --tier 3 blank-whole")).unwrap(),
            Invocation::Run {
                tier: 3,
                keep: KeepDisks::OnFailure,
                names: words("blank-whole")
            }
        );
        assert_eq!(
            Invocation::parse(&words("run")).unwrap(),
            Invocation::Run {
                tier: DEFAULT_TIER,
                keep: KeepDisks::OnFailure,
                names: Vec::new()
            }
        );
        assert_eq!(
            Invocation::parse(&words("run --keep-disks --tier 1")).unwrap(),
            Invocation::Run {
                tier: 1,
                keep: KeepDisks::Always,
                names: Vec::new()
            }
        );
    }

    #[test]
    fn unknown_commands_are_refused() {
        assert!(Invocation::parse(&words("list extra")).is_err());
        assert!(Invocation::parse(&words("install")).is_err());
        assert!(Invocation::parse(&[]).is_err());
        assert!(Invocation::parse(&words("run --keep")).is_err());
    }
}
