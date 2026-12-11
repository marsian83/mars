mod cli;
mod engine;
mod findings;
mod fixtures;
mod guest;
mod hex;
mod host;
mod line_channel;
mod matrix;
mod qemu;
mod report;
mod runs;
mod workspace;

use std::env;
use std::process::ExitCode;

use cli::Invocation;
use matrix::Matrix;
use workspace::Workspace;

#[expect(
    clippy::print_stderr,
    reason = "the run's own failure goes to the terminal that started it"
)]
fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("mars-vmtest: {error:#}");
            ExitCode::from(2)
        }
    }
}

fn run() -> anyhow::Result<bool> {
    let args: Vec<String> = env::args().skip(1).collect();
    let invocation = Invocation::parse(&args)?;
    let workspace = Workspace::from_environment()?;
    let matrix = Matrix::load(&workspace.source)?;
    match invocation {
        Invocation::List => {
            for selected in runs::everything(&matrix)? {
                report::say(&format!(
                    "{:<28} tier {}  {:<9} {}",
                    selected.name(),
                    selected.tier(),
                    report::kind_word(selected.kind()),
                    selected.fixture()
                ))?;
            }
            Ok(true)
        }
        Invocation::Run { tier, keep, names } => {
            runs::run_selected(&workspace, &matrix, tier, keep, &names)
        }
        Invocation::Fixtures { names } => {
            runs::build_fixtures(&workspace, &matrix, &names)?;
            Ok(true)
        }
    }
}
