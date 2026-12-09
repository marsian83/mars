use super::{Sl, text};

pub(crate) struct Names<'a>(&'a Sl);

impl text::Names for Names<'_> {
    fn person(&self, id: &str) -> Option<String> {
        self.0.people.name(id)
    }

    fn channel(&self, id: &str) -> Option<String> {
        self.0.store.group_name(id)
    }

    fn custom(&self, name: &str) -> bool {
        self.0.is_custom(name)
    }
}

pub(crate) struct Channels<'a>(&'a Sl);

impl text::Channels for Channels<'_> {
    fn by_name(&self, name: &str) -> Option<String> {
        let found = self.0.store.chats(50, name).ok()?;
        found
            .into_iter()
            .find(|chat| chat.name == name && matches!(chat.kind.as_str(), "channel" | "private"))
            .map(|chat| chat.id)
    }

    fn is_channel(&self, id: &str) -> bool {
        matches!(self.0.store.kind(id).as_str(), "channel" | "private")
    }
}

impl Sl {
    pub(super) fn names(&self) -> Names<'_> {
        Names(self)
    }

    pub(super) fn channels(&self) -> Channels<'_> {
        Channels(self)
    }
}
