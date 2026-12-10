use zbus::fdo::DBusProxy;
use zbus::match_rule::Builder as MatchRuleBuilder;
use zbus::message::Type as MessageType;
use zbus::names::BusName;
use zbus::{Connection, MatchRule, Message, MessageStream};

const BUS: &str = "org.freedesktop.DBus";

#[derive(Clone, Copy)]
pub enum Watched<'a> {
    Name(&'a str),
    Namespace(&'a str),
}

pub fn rule(watched: Watched<'_>) -> zbus::Result<MatchRule<'static>> {
    let builder = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .sender(BUS)?
        .interface(BUS)?
        .member("NameOwnerChanged")?;
    match watched {
        Watched::Name(name) => builder.arg(0, name.to_owned()),
        Watched::Namespace(namespace) => builder.arg0ns(namespace.to_owned()),
    }
    .map(MatchRuleBuilder::build)
}

pub async fn stream(
    connection: &Connection,
    watched: Watched<'_>,
    queued: usize,
) -> zbus::Result<MessageStream> {
    MessageStream::for_match_rule(rule(watched)?, connection, Some(queued)).await
}

pub enum Change {
    Vanished,
    Taken(String),
}

impl Change {
    #[must_use]
    pub fn owner(self) -> Option<String> {
        match self {
            Change::Vanished => None,
            Change::Taken(owner) => Some(owner),
        }
    }
}

#[must_use]
pub fn changed(message: &Message) -> Option<Change> {
    let (_name, _old, new) = message
        .body()
        .deserialize::<(String, String, String)>()
        .ok()?;
    Some(if new.is_empty() {
        Change::Vanished
    } else {
        Change::Taken(new)
    })
}

pub async fn current(connection: &Connection, name: &str) -> Option<String> {
    let bus = DBusProxy::new(connection).await.ok()?;
    let owner = bus
        .get_name_owner(BusName::try_from(name.to_owned()).ok()?)
        .await;
    owner.ok().map(|owner| owner.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_matched_exactly_and_a_namespace_by_prefix() {
        let exact = rule(Watched::Name("org.mars.Link")).unwrap().to_string();
        let prefix = rule(Watched::Namespace("org.mars.Inbox"))
            .unwrap()
            .to_string();
        assert!(
            exact.contains("member='NameOwnerChanged'") && exact.contains("arg0='org.mars.Link'")
        );
        assert!(prefix.contains("arg0namespace='org.mars.Inbox'"));
    }
}
