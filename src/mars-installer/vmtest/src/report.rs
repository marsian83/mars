use std::fmt::Write as _;
use std::fs;
use std::io;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::time::Instant;

use serde::Serialize;

use crate::findings::Findings;

const RESULTS_FILE: &str = "results.json";
const TIMINGS_FILE: &str = "timings.tsv";

pub(crate) enum Verdict {
    Checked(Findings),
    Skipped(String),
}

#[derive(Debug, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub(crate) enum Outcome {
    Passed,
    Failed { findings: Vec<String> },
    Broken { error: String },
    Skipped { why: String },
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CaseKind {
    Install,
    Cut,
    Graphics,
    FirmwareBoot,
}

#[derive(Debug, Default, Serialize)]
pub(crate) struct Timings(Vec<Timing>);

#[derive(Debug, Serialize)]
struct Timing {
    what: &'static str,
    seconds: f64,
}

#[derive(Debug, Serialize)]
pub(crate) struct CaseReport {
    pub(crate) name: String,
    pub(crate) kind: CaseKind,
    #[serde(flatten)]
    pub(crate) outcome: Outcome,
    pub(crate) timings: Timings,
    pub(crate) logs: PathBuf,
}

impl Timings {
    pub(crate) fn mark(&mut self, what: &'static str, since: Instant) {
        self.0.push(Timing {
            what,
            seconds: since.elapsed().as_secs_f64(),
        });
    }
}

impl Outcome {
    pub(crate) fn from_result(result: anyhow::Result<Verdict>) -> Self {
        match result {
            Ok(Verdict::Checked(findings)) if findings.is_empty() => Self::Passed,
            Ok(Verdict::Checked(findings)) => Self::Failed {
                findings: findings.into_vec(),
            },
            Ok(Verdict::Skipped(why)) => Self::Skipped { why },
            Err(error) => Self::Broken {
                error: format!("{error:#}"),
            },
        }
    }

    pub(crate) fn counts_as_passed(&self) -> bool {
        matches!(self, Self::Passed | Self::Skipped { .. })
    }

    fn word(&self) -> &'static str {
        match self {
            Self::Passed => "PASSED",
            Self::Failed { .. } => "FAILED",
            Self::Broken { .. } => "BROKEN",
            Self::Skipped { .. } => "skipped",
        }
    }
}

impl CaseReport {
    pub(crate) fn summary(&self) -> String {
        let mut line = format!(
            "{:<8} {:<9} {}",
            self.outcome.word(),
            kind_word(self.kind),
            self.name
        );
        for timing in &self.timings.0 {
            write!(line, "  {}={:.0}s", timing.what, timing.seconds)
                .expect("writing to a String never fails");
        }
        match &self.outcome {
            Outcome::Passed => {}
            Outcome::Failed { findings } => {
                for finding in findings {
                    write!(line, "\n         {finding}").expect("writing to a String never fails");
                }
            }
            Outcome::Broken { error } => {
                write!(line, "\n         {error}").expect("writing to a String never fails");
            }
            Outcome::Skipped { why } => {
                write!(line, ": {why}").expect("writing to a String never fails");
            }
        }
        line
    }
}

pub(crate) fn say(line: &str) -> io::Result<()> {
    writeln!(io::stdout().lock(), "{line}")
}

pub(crate) fn write(dir: &Path, reports: &[CaseReport]) -> anyhow::Result<()> {
    fs::write(dir.join(RESULTS_FILE), serde_json::to_vec_pretty(reports)?)?;
    let mut timings = String::from("case\twhat\tseconds\n");
    for report in reports {
        for timing in &report.timings.0 {
            writeln!(
                timings,
                "{}\t{}\t{:.1}",
                report.name, timing.what, timing.seconds
            )
            .expect("writing to a String never fails");
        }
    }
    fs::write(dir.join(TIMINGS_FILE), timings)?;
    Ok(())
}

pub(crate) fn kind_word(kind: CaseKind) -> &'static str {
    match kind {
        CaseKind::Install => "install",
        CaseKind::Cut => "cut",
        CaseKind::Graphics => "graphics",
        CaseKind::FirmwareBoot => "firmware",
    }
}
