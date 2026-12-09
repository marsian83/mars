use serde::Serialize;

use crate::carrier::LinkKind;
use crate::carrier::Via;
use crate::store::Group;

#[derive(Clone, Debug)]
pub struct DeviceView {
    pub key: String,
    pub name: String,
    pub link: Option<LinkKind>,
    pub address: String,
    pub presence: String,
    pub direct_group: Option<Group>,
}

impl DeviceView {
    #[must_use]
    pub fn is_linked(&self) -> bool {
        self.link.is_some()
    }

    #[must_use]
    pub fn via(&self) -> Option<Via> {
        self.link.map(LinkKind::via)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DeviceJson<'a> {
    key: &'a str,
    name: &'a str,
    via: Option<Via>,
    address: &'a str,
    presence: &'a str,
    direct_group: Option<&'a Group>,
}

impl Serialize for DeviceView {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        DeviceJson {
            key: &self.key,
            name: &self.name,
            via: self.via(),
            address: &self.address,
            presence: &self.presence,
            direct_group: self.direct_group.as_ref(),
        }
        .serialize(serializer)
    }
}
