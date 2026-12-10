use zbus::zvariant::{SerializeDict, Type};

#[derive(Debug, Clone, Default, SerializeDict, Type)]
#[zvariant(signature = "a{sv}")]
pub(crate) struct Activity {
    pub parent: String,
    pub person: String,
    pub name: String,
    pub what: String,
    pub picture: String,
}
