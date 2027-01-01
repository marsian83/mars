use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::sync::Mutex;

use super::accounts::{Accounts, HomeFolder, NewAccount, People, Person};
use super::crypt;
use super::password::{self, NewPassword, PasswordError};
use super::picture;
use super::root_half;
use super::root_half::FirstDesktop;
use super::secret::Secret;
use crate::hub::Hub;
use crate::mailbox::{Cmd, CmdError};
use crate::util::file_chooser::{self, Ask, AskingApp, Filter};
use crate::util::xdg;

const PICK_KEY: &str = "account-picture";
const PICK_TITLE: &str = "Picture";
const PICTURES: &str = "Pictures";
const PICTURE_GLOBS: [&str; 3] = ["*.jpg", "*.jpeg", "*.png"];
const PICTURES_DIR: &str = "PICTURES";
const FACE_FILE: &str = ".face";
const REFUSED: &str = "refused";
const FAILED: &str = "failed";
const WRONG_PASSWORD: &str = "wrong_password";
const LONGEST_USER_NAME: usize = 32;

pub(super) async fn answer(hub: Hub, accounts: Accounts, admin_turn: Arc<Mutex<()>>, cmd: Cmd) {
    let Cmd {
        verb,
        mut args,
        reply,
        ..
    } = cmd;
    let answer = match verb.as_str() {
        "users.set_name" => set_full_name(&accounts, &args).await,
        "users.set_picture" => set_picture(&hub, &accounts, &args).await,
        "users.password" => change_password(&mut args).await,
        "users.set_password" => set_password(&accounts, &mut args).await,
        "users.add" => add(&mut args).await,
        "users.show" => show(&accounts, &args).await,
        "users.set_first" => set_first(&accounts, &args).await,
        "users.remove" => {
            let _turn = admin_turn.lock().await;
            remove(&accounts, &args).await
        }
        "users.set_admin" => {
            let _turn = admin_turn.lock().await;
            set_admin(&accounts, &args).await
        }
        _ => Err(CmdError::unknown(format!("no command {verb}"))),
    };
    reply.send(answer);
}

async fn set_full_name(accounts: &Accounts, args: &Value) -> Result<Value, CmdError> {
    let full_name = text_arg(args, "name")?.trim();
    let me = accounts
        .me()
        .await
        .map_err(|error| CmdError::from(&error))?;
    accounts
        .set_full_name(&me, full_name)
        .await
        .map_err(|error| CmdError::from(&error))?;
    Ok(json!({}))
}

async fn set_picture(hub: &Hub, accounts: &Accounts, args: &Value) -> Result<Value, CmdError> {
    let chosen = match args.get("path").and_then(Value::as_str) {
        Some(path) => PathBuf::from(path),
        None => match chosen_picture(hub).await? {
            Some(path) => path,
            None => return Ok(json!({"path": null})),
        },
    };
    let file = chosen
        .to_str()
        .ok_or_else(|| CmdError::bad_request("the picture's path isn't UTF-8".into()))?;
    let me = accounts
        .me()
        .await
        .map_err(|error| CmdError::from(&error))?;
    let copy = copy_to_give(&chosen).await?;
    let given = copy.as_deref().unwrap_or(&chosen);
    let set = picture_set(accounts, &me, given).await;
    if let Some(copy) = &copy
        && let Err(error) = tokio::fs::remove_file(copy).await
    {
        log::warn!("users: can't remove {}: {error}", copy.display());
    }
    set?;
    Ok(json!({"path": file}))
}

async fn picture_set(accounts: &Accounts, me: &Person, picture: &Path) -> Result<(), CmdError> {
    let file = picture
        .to_str()
        .ok_or_else(|| CmdError::bad_request("the picture's path isn't UTF-8".into()))?;
    accounts
        .set_picture(me, file)
        .await
        .map_err(|error| CmdError::from(&error))?;
    let picture = picture.to_path_buf();
    let failed =
        |error: String| CmdError::new(FAILED, format!("copying the picture to ~/.face: {error}"));
    tokio::task::spawn_blocking(move || {
        picture::placed_as_face(&picture, &xdg::home().join(FACE_FILE))
    })
    .await
    .map_err(|error| failed(error.to_string()))?
    .map_err(|error| failed(error.to_string()))
}

async fn copy_to_give(chosen: &Path) -> Result<Option<PathBuf>, CmdError> {
    let failed = |error: String| CmdError::new(FAILED, format!("preparing the picture: {error}"));
    let chosen = chosen.to_path_buf();
    tokio::task::spawn_blocking(move || picture::copy_to_give(&chosen))
        .await
        .map_err(|error| failed(error.to_string()))?
        .map_err(|error| failed(error.to_string()))
}

async fn chosen_picture(hub: &Hub) -> Result<Option<PathBuf>, CmdError> {
    let pictures = xdg::user_dir_named(PICTURES_DIR);
    let ask = Ask {
        app: AskingApp::settings(),
        key: PICK_KEY,
        title: PICK_TITLE,
        filter: Some(Filter::of_globs(PICTURES, &PICTURE_GLOBS)),
        multiple: false,
        folder: pictures.as_deref(),
    };
    let chosen = file_chooser::files_chosen(hub, &ask).await?;
    Ok(chosen.into_iter().next())
}

async fn change_password(args: &mut Value) -> Result<Value, CmdError> {
    let current = secret_arg(args, "old")?;
    let new = secret_arg(args, "new")?;
    if new.is_empty() {
        return Err(CmdError::bad_request("the new password is empty".into()));
    }
    let passwords = NewPassword {
        current: &current,
        new: &new,
    };
    password::change(&passwords)
        .await
        .map_err(|error| match error {
            PasswordError::WrongCurrent => CmdError::new(WRONG_PASSWORD, error.to_string()),
            PasswordError::Refused(_) => CmdError::new(REFUSED, error.to_string()),
            PasswordError::NotStarted(_) | PasswordError::Stalled | PasswordError::Talk(_) => {
                CmdError::new(FAILED, error.to_string())
            }
        })?;
    Ok(json!({}))
}

async fn hashed_password(args: &mut Value) -> Result<String, CmdError> {
    let password = secret_arg(args, "password")?;
    if password.is_empty() {
        return Err(CmdError::bad_request("the password is empty".into()));
    }
    tokio::task::spawn_blocking(move || crypt::yescrypt_hash(&password))
        .await
        .map_err(|error| CmdError::new(FAILED, format!("hashing the password: {error}")))?
        .map_err(|error| CmdError::new(FAILED, error.to_string()))
}

async fn set_password(accounts: &Accounts, args: &mut Value) -> Result<Value, CmdError> {
    let hashed = hashed_password(args).await?;
    let people = accounts
        .people()
        .await
        .map_err(|error| CmdError::from(&error))?;
    let person = other_person(&people, args)?;
    accounts
        .set_password(&person.path, &hashed)
        .await
        .map_err(|error| CmdError::from(&error))?;
    Ok(json!({}))
}

async fn add(args: &mut Value) -> Result<Value, CmdError> {
    let hashed = hashed_password(args).await?;
    let name = text_arg(args, "name")?;
    if !is_user_name(name) {
        return Err(CmdError::bad_request(format!(
            "“{name}” can't be a user name: lower-case letters, digits, _ and -, starting with a letter or _"
        )));
    }
    let account = NewAccount {
        name,
        full_name: text_arg(args, "full_name")?.trim(),
        admin: args
            .get("admin")
            .and_then(Value::as_bool)
            .unwrap_or_default(),
    };
    root_half::add(&account, &hashed).await?;
    Ok(json!({"name": name}))
}

async fn remove(accounts: &Accounts, args: &Value) -> Result<Value, CmdError> {
    let people = accounts
        .people()
        .await
        .map_err(|error| CmdError::from(&error))?;
    let person = other_person(&people, args)?;
    if person.admin && people.administrators() == 1 {
        return Err(CmdError::new(REFUSED, root_half::LAST_ADMINISTRATOR.into()));
    }
    let signed_in = accounts
        .signed_in(person)
        .await
        .map_err(|error| CmdError::from(&error))?;
    if signed_in {
        return Err(CmdError::new(REFUSED, root_half::signed_in(&person.name)));
    }
    let home = home_folder(args);
    if home == HomeFolder::Deleted {
        check_home_is_theirs(&people, person).await?;
    }
    root_half::remove(&person.name, home).await?;
    Ok(json!({}))
}

async fn show(accounts: &Accounts, args: &Value) -> Result<Value, CmdError> {
    let people = accounts
        .people()
        .await
        .map_err(|error| CmdError::from(&error))?;
    let person = other_person(&people, args)?;
    root_half::show(&person.name).await?;
    Ok(json!({}))
}

async fn set_first(accounts: &Accounts, args: &Value) -> Result<Value, CmdError> {
    let first = if args.get("uid").is_some_and(Value::is_null) {
        FirstDesktop::LastUsed
    } else {
        let uid = uid_arg(args)?;
        let people = accounts
            .people()
            .await
            .map_err(|error| CmdError::from(&error))?;
        let person = people.person(uid).ok_or_else(|| no_account(uid))?;
        FirstDesktop::Of(person.name.clone())
    };
    root_half::choose_first(&first).await?;
    Ok(json!({}))
}

async fn set_admin(accounts: &Accounts, args: &Value) -> Result<Value, CmdError> {
    let admin = args
        .get("on")
        .and_then(Value::as_bool)
        .ok_or_else(|| CmdError::bad_request("users.set_admin needs on".into()))?;
    let people = accounts
        .people()
        .await
        .map_err(|error| CmdError::from(&error))?;
    let person = other_person(&people, args)?;
    if !admin && person.admin && people.administrators() == 1 {
        return Err(CmdError::new(
            REFUSED,
            "There has to be one administrator".into(),
        ));
    }
    accounts
        .set_admin(person, admin)
        .await
        .map_err(|error| CmdError::from(&error))?;
    Ok(json!({}))
}

async fn check_home_is_theirs(people: &People, person: &Person) -> Result<(), CmdError> {
    let owner = match tokio::fs::metadata(&person.home).await {
        Ok(found) => found.uid(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(CmdError::new(
                FAILED,
                format!("looking at {}: {error}", person.home),
            ));
        }
    };
    if owner != person.uid || people.home_holds_another(person) {
        return Err(CmdError::new(
            REFUSED,
            format!(
                "{} isn't only theirs, so it can't be deleted. Keep their files instead",
                person.home
            ),
        ));
    }
    Ok(())
}

fn home_folder(args: &Value) -> HomeFolder {
    if args.get("delete_files").and_then(Value::as_bool) == Some(true) {
        HomeFolder::Deleted
    } else {
        HomeFolder::Kept
    }
}

fn other_person<'a>(people: &'a People, args: &Value) -> Result<&'a Person, CmdError> {
    let uid = uid_arg(args)?;
    if uid == people.me.uid {
        return Err(CmdError::new(REFUSED, "That's your own account".into()));
    }
    people.other(uid).ok_or_else(|| no_account(uid))
}

fn uid_arg(args: &Value) -> Result<u32, CmdError> {
    args.get("uid")
        .and_then(Value::as_u64)
        .and_then(|uid| u32::try_from(uid).ok())
        .ok_or_else(|| CmdError::bad_request("a uid is needed".into()))
}

fn no_account(uid: u32) -> CmdError {
    CmdError::not_found(format!("no account with uid {uid}"))
}

fn is_user_name(name: &str) -> bool {
    let mut letters = name.chars();
    let Some(first) = letters.next() else {
        return false;
    };
    name.len() <= LONGEST_USER_NAME
        && (first.is_ascii_lowercase() || first == '_')
        && letters.all(|letter| {
            letter.is_ascii_lowercase() || letter.is_ascii_digit() || letter == '_' || letter == '-'
        })
}

fn text_arg<'a>(args: &'a Value, name: &str) -> Result<&'a str, CmdError> {
    args.get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| CmdError::bad_request(format!("{name} is needed")))
}

fn secret_arg(args: &mut Value, name: &str) -> Result<Secret, CmdError> {
    match args.get_mut(name).map(Value::take) {
        Some(Value::String(text)) => Ok(Secret::from_text(text)),
        _ => Err(CmdError::bad_request(format!("{name} is needed"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_names_follow_the_useradd_rule() {
        assert!(is_user_name("alice"));
        assert!(is_user_name("_bob-2"));
        assert!(!is_user_name(""));
        assert!(!is_user_name("2alice"));
        assert!(!is_user_name("Alice"));
        assert!(!is_user_name("al ice"));
        assert!(!is_user_name(&"a".repeat(33)));
    }

    #[test]
    fn a_secret_is_taken_out_of_the_args() {
        let mut args = json!({"old": "one", "new": "two"});
        let old = secret_arg(&mut args, "old").unwrap();
        assert_eq!(old.as_bytes(), b"one");
        assert_eq!(args["old"], Value::Null);
    }

    #[test]
    fn files_go_only_when_asked_in_so_many_words() {
        assert_eq!(home_folder(&json!({"uid": 1001})), HomeFolder::Kept);
        for (asked, home) in [
            (json!(false), HomeFolder::Kept),
            (json!("yes"), HomeFolder::Kept),
            (json!(true), HomeFolder::Deleted),
        ] {
            assert_eq!(home_folder(&json!({"delete_files": asked})), home);
        }
    }
}
