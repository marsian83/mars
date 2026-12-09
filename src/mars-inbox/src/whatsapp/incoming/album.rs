use std::borrow::Cow;

use whatsapp_rust::prelude::*;

pub(super) fn child(message: &wa::Message) -> Option<Cow<'_, wa::Message>> {
    let child = message
        .associated_child_message
        .as_option()?
        .message
        .as_option()?;
    let association = |m: &wa::Message| {
        m.message_context_info
            .as_option()
            .and_then(|c| c.message_association.as_option())
            .cloned()
    };
    match (association(child), association(message)) {
        (None, Some(outer)) => {
            let mut child = child.clone();
            let mut context = child
                .message_context_info
                .as_option()
                .cloned()
                .unwrap_or_default();
            context.message_association = MessageField::some(outer);
            child.message_context_info = MessageField::some(context);
            Some(Cow::Owned(child))
        }
        _ => Some(Cow::Borrowed(child)),
    }
}

pub(in crate::whatsapp) fn album_of(message: &wa::Message) -> String {
    use wa::message_association::AssociationType;
    message
        .message_context_info
        .as_option()
        .and_then(|c| c.message_association.as_option())
        .filter(|a| a.association_type == Some(AssociationType::MEDIA_ALBUM))
        .and_then(|a| a.parent_message_key.as_option())
        .and_then(|key| key.id.clone())
        .unwrap_or_default()
}
