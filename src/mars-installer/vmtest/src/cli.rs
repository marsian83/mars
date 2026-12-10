use anyhow::Context;

const USAGE: &str = "usage:
  mars-vmtest list
  mars-vmtest run [--tier N] [NAME...]
  mars-vmtest fixtures [NAME...]";
const DEFAULT_TIER: u8 = 2;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Invocation {
    List,
    Run { tier: u8, names: Vec<String> },
    Fixtures { names: Vec<String> },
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

fn parse_run(rest: &[String]) -> anyhow::Result<Invocation> {
    match rest {
        [flag, tier, names @ ..] if flag == "--tier" => Ok(Invocation::Run {
            tier: tier.parse().with_context(|| format!("--tier {tier}"))?,
            names: names.to_vec(),
        }),
        names => Ok(Invocation::Run {
            tier: DEFAULT_TIER,
            names: names.to_vec(),
        }),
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
                names: words("blank-whole")
            }
        );
        assert_eq!(
            Invocation::parse(&words("run")).unwrap(),
            Invocation::Run {
                tier: DEFAULT_TIER,
                names: Vec::new()
            }
        );
    }

    #[test]
    fn unknown_commands_are_refused() {
        assert!(Invocation::parse(&words("list extra")).is_err());
        assert!(Invocation::parse(&words("install")).is_err());
        assert!(Invocation::parse(&[]).is_err());
    }
}
