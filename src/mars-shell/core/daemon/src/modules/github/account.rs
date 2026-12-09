use std::process::{Output, Stdio};
use std::time::Duration;

use tokio::time;

use super::gh;

pub(super) const TOPIC: &str = "github.account";
const READ_LIMIT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Account {
    pub(super) installed: bool,
    pub(super) login: Option<String>,
}

impl Account {
    pub(super) async fn read() -> Account {
        if !gh::installed() {
            return Account::default();
        }
        Account {
            installed: true,
            login: signed_in_login().await,
        }
    }
}

async fn signed_in_login() -> Option<String> {
    let mut command = gh::command(&["config", "get", "-h", gh::HOST, "user"]);
    command.stdout(Stdio::piped());
    match time::timeout(READ_LIMIT, command.output()).await {
        Ok(Ok(output)) => login_in(&output),
        Ok(Err(error)) => {
            log::warn!("github: gh config get user: {error}");
            None
        }
        Err(_) => {
            log::warn!("github: gh config get user took over {READ_LIMIT:?}");
            None
        }
    }
}

#[must_use]
fn login_in(output: &Output) -> Option<String> {
    if !output.status.success() {
        return None;
    }
    let login = String::from_utf8_lossy(&output.stdout).trim().to_string();
    Some(login).filter(|login| !login.is_empty())
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::ExitStatusExt;
    use std::process::ExitStatus;

    use super::*;

    fn answered(exit_code: i32, stdout: &str) -> Output {
        Output {
            status: ExitStatus::from_raw(exit_code << 8),
            stdout: stdout.as_bytes().to_vec(),
            stderr: Vec::new(),
        }
    }

    #[test]
    fn the_saved_user_is_the_login() {
        assert_eq!(login_in(&answered(0, "alice\n")), Some("alice".into()));
    }

    #[test]
    fn no_saved_user_or_an_empty_one_is_signed_out() {
        assert_eq!(login_in(&answered(1, "")), None);
        assert_eq!(login_in(&answered(0, "\n")), None);
    }
}
