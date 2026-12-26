use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use tokio::task;

use super::accounts::HomeFolder;
use super::accounts::NewAccount;
use crate::mailbox::CmdError;
use crate::util::root_socket;
use crate::util::root_socket::Code;
use crate::util::root_socket::PASSWORD_ASK_WITHIN;
use crate::util::root_socket::READ_WITHIN;
use crate::util::root_socket::RootFailure;
use crate::util::root_socket::Wording;
use crate::util::system_root;

const PEOPLE: &str = "run/mars/people.sock";
const DESKTOPS: &str = "run/mars/desktops.sock";
const REFUSED: &str = "refused";
const LAST_USED: &str = "last";
pub(super) const LAST_ADMINISTRATOR: &str = "The last administrator can't be removed";
const NOT_ALLOWED: &str = "Nothing was changed: the password wasn't given";
const PEOPLE_WORDING: Wording = Wording {
    not_set_up: "Adding and removing people isn't set up yet: run setup.sh.",
    denied: NOT_ALLOWED,
    unanswered: "Nothing answered, so look whether it was done before trying again.",
};
const DESKTOPS_WORDING: Wording = Wording {
    not_set_up: "Signing in to other people's desktops isn't set up yet: run setup.sh.",
    denied: NOT_ALLOWED,
    unanswered: "Their desktop didn't answer.",
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum FirstDesktop {
    LastUsed,
    Of(String),
}

async fn asked(socket: &str, request: String, within: Duration) -> Result<(), RootFailure> {
    let socket: PathBuf = system_root().join(socket);
    task::spawn_blocking(move || root_socket::asked(&socket, &request, within))
        .await
        .unwrap_or(Err(RootFailure::Unanswered))
}

pub(super) async fn add(account: &NewAccount<'_>, hashed: &str) -> Result<(), CmdError> {
    let kind = if account.admin { "admin" } else { "standard" };
    let request = format!("add {} {kind} {hashed} {}", account.name, account.full_name);
    asked(PEOPLE, request, PASSWORD_ASK_WITHIN)
        .await
        .map_err(|failure| people_error(&failure, account.name))
}

pub(super) async fn remove(name: &str, home: HomeFolder) -> Result<(), CmdError> {
    let files = match home {
        HomeFolder::Kept => "keep",
        HomeFolder::Deleted => "delete",
    };
    asked(
        PEOPLE,
        format!("remove {name} {files}"),
        PASSWORD_ASK_WITHIN,
    )
    .await
    .map_err(|failure| people_error(&failure, name))
}

pub(super) async fn show(name: &str) -> Result<(), CmdError> {
    asked(DESKTOPS, format!("show {name}"), READ_WITHIN)
        .await
        .map_err(|failure| {
            if let RootFailure::Refused(reason) = &failure {
                log::warn!("users: showing another desktop: {reason}");
            }
            failure.to_cmd_error(&DESKTOPS_WORDING)
        })
}

pub(super) async fn choose_first(first: &FirstDesktop) -> Result<(), CmdError> {
    let choice = match first {
        FirstDesktop::LastUsed => LAST_USED,
        FirstDesktop::Of(name) => name,
    };
    asked(DESKTOPS, format!("first {choice}"), PASSWORD_ASK_WITHIN)
        .await
        .map_err(|failure| failure.to_cmd_error(&DESKTOPS_WORDING))
}

fn people_error(failure: &RootFailure, name: &str) -> CmdError {
    let refused = |text: String| CmdError::new(REFUSED, text);
    let home = Path::new("/home").join(name);
    match failure.code() {
        Some(Code::Refused("name-taken")) => refused(format!("“{name}” is already taken")),
        Some(Code::Refused("home-exists")) => refused(format!(
            "There is already a folder {}. Move it away or choose another user name",
            home.display()
        )),
        Some(Code::Refused("signed-in")) => refused(signed_in(name)),
        Some(Code::Refused("still-running")) => refused(format!(
            "Something {name} left running wouldn't stop. Restart the computer and try again"
        )),
        Some(Code::Refused("last-administrator")) => refused(LAST_ADMINISTRATOR.to_string()),
        Some(Code::Refused("not-a-request")) => {
            refused("The name can have at most 128 letters and no colon".to_string())
        }
        Some(Code::Failed("half-made")) => CmdError::new(
            "failed",
            format!("{name} was made but couldn't be set up, and removing it failed"),
        ),
        Some(Code::Failed("create" | "set-up")) => {
            CmdError::new("failed", format!("{name} couldn't be added"))
        }
        Some(Code::Failed("remove")) => {
            CmdError::new("failed", format!("{name} couldn't be removed"))
        }
        Some(Code::Failed("files")) => CmdError::new(
            "failed",
            format!("{name}'s files couldn't be closed off or deleted"),
        ),
        Some(Code::Refused(_) | Code::Failed(_)) | None => failure.to_cmd_error(&PEOPLE_WORDING),
    }
}

#[must_use]
pub(super) fn signed_in(name: &str) -> String {
    format!("{name} is signed in. They have to sign out first")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_refusal_says_what_to_do_and_none_shows_a_code() {
        for (answer, code) in [
            ("refused name-taken", "refused"),
            ("refused home-exists", "refused"),
            ("refused signed-in", "refused"),
            ("refused not-a-request", "refused"),
            ("failed create", "failed"),
            ("failed set-up", "failed"),
            ("failed half-made", "failed"),
            ("failed remove", "failed"),
            ("failed files", "failed"),
            ("refused still-running", "refused"),
            ("refused last-administrator", "refused"),
            ("denied", "denied"),
        ] {
            let error = people_error(&RootFailure::Refused(answer.into()), "bob");
            assert_eq!(error.code, code, "{answer}");
            assert!(!error.msg.contains(answer), "{answer}: {}", error.msg);
        }
    }
}
