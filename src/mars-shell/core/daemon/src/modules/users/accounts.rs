use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use zbus::zvariant::{DynamicType, OwnedObjectPath, OwnedValue, Type};
use zbus::{Connection, MatchRule, MessageStream};

use crate::util::bus_call::{self, Call, CallError, Target};
use crate::util::bus_json::json_of;
use crate::util::login_session::{LOGIND, LOGIND_PATH, MANAGER};
use crate::util::objmgr;
use crate::util::people::signs_in;

const SERVICE: &str = "org.freedesktop.Accounts";
const PATH: &str = "/org/freedesktop/Accounts";
const ACCOUNTS: &str = "org.freedesktop.Accounts";
const USER: &str = "org.freedesktop.Accounts.User";
const LOGIND_USER: &str = "org.freedesktop.login1.User";
const SIGNED_IN: [&str; 2] = ["online", "active"];
const STANDARD: i32 = 0;
const ADMINISTRATOR: i32 = 1;
const NO_HINT: &str = "";
const CHANGES_QUEUE: usize = 64;
const READ_WITHIN: Duration = Duration::from_secs(10);
const ASK_WITHIN: Duration = Duration::from_mins(5);

type Properties = HashMap<String, OwnedValue>;
type LogindUser = (u32, String, OwnedObjectPath);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Person {
    pub path: String,
    pub uid: u32,
    pub name: String,
    pub full_name: String,
    pub picture: String,
    pub home: String,
    pub admin: bool,
    pub signs_in: bool,
    pub last_sign_in: Option<i64>,
}

impl Person {
    fn of(path: &str, properties: &Properties) -> Option<Person> {
        if field(properties, "SystemAccount").as_bool() == Some(true) {
            return None;
        }
        let uid = u32::try_from(field(properties, "Uid").as_u64()?).ok()?;
        let locked = field(properties, "Locked").as_bool() == Some(true);
        let name = field(properties, "UserName").as_str()?.to_string();
        Some(Person {
            path: path.to_string(),
            uid,
            full_name: text(properties, "RealName"),
            picture: text(properties, "IconFile"),
            home: text(properties, "HomeDirectory"),
            admin: field(properties, "AccountType").as_i64() == Some(i64::from(ADMINISTRATOR)),
            signs_in: !locked && signs_in(&name, uid, &text(properties, "Shell")),
            name,
            last_sign_in: field(properties, "LoginTime")
                .as_i64()
                .filter(|&seconds| seconds > 0),
        })
    }

    pub(super) fn json(&self) -> Value {
        json!({
            "uid": self.uid,
            "name": self.name,
            "full_name": self.full_name,
            "picture": self.picture,
            "home": self.home,
            "admin": self.admin,
            "signs_in": self.signs_in,
            "last_sign_in": self.last_sign_in,
        })
    }

    fn json_for_others(&self) -> Value {
        let mut value = self.json();
        if Path::new(&self.picture).starts_with(&self.home) {
            value["picture"] = json!("");
        }
        value
    }
}

fn field(properties: &Properties, name: &str) -> Value {
    properties
        .get(name)
        .map_or(Value::Null, |value| json_of(value))
}

fn text(properties: &Properties, name: &str) -> String {
    field(properties, name)
        .as_str()
        .unwrap_or_default()
        .to_string()
}

pub(super) struct People {
    pub me: Person,
    pub others: Vec<Person>,
}

impl People {
    pub(super) fn json(&self) -> Value {
        let others: Vec<Value> = self.others.iter().map(Person::json_for_others).collect();
        json!({"me": self.me.json(), "others": others})
    }

    pub(super) fn person(&self, uid: u32) -> Option<&Person> {
        if self.me.uid == uid {
            return Some(&self.me);
        }
        self.other(uid)
    }

    pub(super) fn named(&self, name: &str) -> Option<&Person> {
        self.others
            .iter()
            .chain([&self.me])
            .find(|person| person.name == name)
    }

    pub(super) fn other(&self, uid: u32) -> Option<&Person> {
        self.others.iter().find(|person| person.uid == uid)
    }

    pub(super) fn home_holds_another(&self, person: &Person) -> bool {
        self.others
            .iter()
            .chain([&self.me])
            .filter(|other| other.uid != person.uid)
            .any(|other| Path::new(&other.home).starts_with(&person.home))
    }

    pub(super) fn administrators(&self) -> usize {
        let others = self.others.iter().filter(|person| person.admin).count();
        others + usize::from(self.me.admin)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HomeFolder {
    Kept,
    Deleted,
}

pub(super) struct NewAccount<'a> {
    pub name: &'a str,
    pub full_name: &'a str,
    pub admin: bool,
}

#[derive(Clone)]
pub(super) struct Accounts {
    connection: Connection,
}

impl Accounts {
    pub(super) fn new(connection: Connection) -> Accounts {
        Accounts { connection }
    }

    pub(super) async fn people(&self) -> Result<People, CallError> {
        let me = self.me().await?;
        let paths: Vec<OwnedObjectPath> = self.read(PATH, ACCOUNTS, "ListCachedUsers", &()).await?;
        let mut others = Vec::new();
        for path in paths.iter().filter(|path| path.as_str() != me.path) {
            if let Some(person) = self.person(path.as_str()).await? {
                others.push(person);
            }
        }
        others.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(People { me, others })
    }

    pub(super) async fn me(&self) -> Result<Person, CallError> {
        let uid = i64::from(rustix::process::getuid().as_raw());
        let path: OwnedObjectPath = self.read(PATH, ACCOUNTS, "FindUserById", &(uid,)).await?;
        self.person(path.as_str()).await?.ok_or_else(|| {
            CallError::Bus(zbus::Error::Failure("you show as a system account".into()))
        })
    }

    async fn person(&self, path: &str) -> Result<Option<Person>, CallError> {
        let properties: Properties = self
            .read(path, objmgr::PROPERTIES, "GetAll", &(USER,))
            .await?;
        Ok(Person::of(path, &properties))
    }

    pub(super) async fn set_full_name(
        &self,
        person: &Person,
        full_name: &str,
    ) -> Result<(), CallError> {
        self.ask(&person.path, USER, "SetRealName", &(full_name,))
            .await
    }

    pub(super) async fn set_picture(&self, person: &Person, file: &str) -> Result<(), CallError> {
        self.ask(&person.path, USER, "SetIconFile", &(file,)).await
    }

    pub(super) async fn set_admin(&self, person: &Person, admin: bool) -> Result<(), CallError> {
        self.ask(
            &person.path,
            USER,
            "SetAccountType",
            &(account_type(admin),),
        )
        .await
    }

    pub(super) async fn set_password(&self, path: &str, hashed: &str) -> Result<(), CallError> {
        self.ask(path, USER, "SetPassword", &(hashed, NO_HINT))
            .await
    }

    pub(super) async fn signed_in(&self, person: &Person) -> Result<bool, CallError> {
        let manager = logind(LOGIND_PATH, MANAGER);
        let users: Vec<LogindUser> = self.within(manager, "ListUsers", &(), READ_WITHIN).await?;
        let Some((_, _, path)) = users.iter().find(|(uid, _, _)| *uid == person.uid) else {
            return Ok(false);
        };
        let user = logind(path.as_str(), objmgr::PROPERTIES);
        let properties: Properties = self
            .within(user, "GetAll", &(LOGIND_USER,), READ_WITHIN)
            .await?;
        Ok(SIGNED_IN.contains(&text(&properties, "State").as_str()))
    }

    pub(super) async fn changes(&self) -> zbus::Result<MessageStream> {
        let rule = MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender(SERVICE)?
            .build();
        MessageStream::for_match_rule(rule, &self.connection, Some(CHANGES_QUEUE)).await
    }

    async fn read<B, R>(
        &self,
        path: &str,
        interface: &str,
        method: &str,
        body: &B,
    ) -> Result<R, CallError>
    where
        B: serde::Serialize + DynamicType,
        R: DeserializeOwned + Type,
    {
        self.within(target(path, interface), method, body, READ_WITHIN)
            .await
    }

    async fn ask<B, R>(
        &self,
        path: &str,
        interface: &str,
        method: &str,
        body: &B,
    ) -> Result<R, CallError>
    where
        B: serde::Serialize + DynamicType,
        R: DeserializeOwned + Type,
    {
        self.within(target(path, interface), method, body, ASK_WITHIN)
            .await
    }

    async fn within<B, R>(
        &self,
        target: Target<'_>,
        method: &str,
        body: &B,
        within: Duration,
    ) -> Result<R, CallError>
    where
        B: serde::Serialize + DynamicType,
        R: DeserializeOwned + Type,
    {
        let call = Call::may_ask_password(method, within);
        bus_call::answered(&self.connection, &target, &call, body).await
    }
}

fn target<'a>(path: &'a str, interface: &'a str) -> Target<'a> {
    Target {
        service: SERVICE,
        path,
        interface,
    }
}

fn logind<'a>(path: &'a str, interface: &'a str) -> Target<'a> {
    Target {
        service: LOGIND,
        path,
        interface,
    }
}

fn account_type(admin: bool) -> i32 {
    if admin { ADMINISTRATOR } else { STANDARD }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn properties(login_time: i64) -> Properties {
        [
            ("Uid", OwnedValue::from(1001_u64)),
            (
                "UserName",
                OwnedValue::from(zbus::zvariant::Str::from_static("bob")),
            ),
            ("LoginTime", OwnedValue::from(login_time)),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_string(), value))
        .collect()
    }

    #[test]
    fn an_account_nobody_signed_in_to_has_no_last_sign_in() {
        let of = |login_time| {
            Person::of("/bob", &properties(login_time))
                .unwrap()
                .last_sign_in
        };
        assert_eq!(of(0), None);
        assert_eq!(of(1_798_000_000), Some(1_798_000_000));
    }

    fn person(uid: u32, home: &str) -> Person {
        Person {
            path: format!("/{uid}"),
            uid,
            name: format!("user{uid}"),
            full_name: String::new(),
            picture: String::new(),
            home: home.to_string(),
            admin: false,
            signs_in: true,
            last_sign_in: None,
        }
    }

    #[test]
    fn a_home_that_is_or_contains_anothers_holds_another() {
        let with_home = |home| People {
            me: person(1000, "/home/alice"),
            others: vec![person(1001, home), person(1002, "/srv/team/charlie")],
        };
        for (home, holds) in [
            ("/home/bob", false),
            ("/home/alice", true),
            ("/srv/team", true),
            ("/srv/tea", false),
        ] {
            let people = with_home(home);
            assert_eq!(
                people.home_holds_another(&people.others[0]),
                holds,
                "{home}"
            );
        }
    }

    #[test]
    fn a_picture_in_someone_elses_private_home_is_no_picture() {
        let pictured = |uid, home: &str, picture: &str| Person {
            picture: picture.to_string(),
            ..person(uid, home)
        };
        let icons = "/var/lib/AccountsService/icons/charlie";
        let shown = People {
            me: pictured(1000, "/home/alice", "/home/alice/.face"),
            others: vec![
                pictured(1001, "/home/bob", "/home/bob/.face"),
                pictured(1002, "/home/charlie", icons),
            ],
        }
        .json();
        assert_eq!(shown["me"]["picture"], "/home/alice/.face");
        assert_eq!(shown["others"][0]["picture"], "");
        assert_eq!(shown["others"][1]["picture"], icons);
    }
}
