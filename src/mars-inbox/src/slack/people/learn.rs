use crate::lock::lock;
use std::sync::Arc;

use log::warn;

use super::person::Person;
use super::picture::picture_file;
use crate::slack::{Sl, availability, sync};

pub(in crate::slack) async fn learn(sl: &Arc<Sl>, id: &str, person: Person) {
    let renamed = sl
        .people
        .get(id)
        .is_none_or(|was| was.name != person.name || was.image != person.image);
    let available = sl
        .people
        .get(id)
        .is_none_or(|was| was.shown_as_available() != person.shown_as_available());
    if let Some(was) = sl.people.get(id)
        && was.image != person.image
    {
        std::fs::remove_file(picture_file(&sl.pictures, id)).ok();
        lock(&sl.people.pictures_asked).remove(id);
    }
    if let Err(e) = sl.store.set_person(id, Some(&person.name), None) {
        warn!("naming {id}: {e}");
    }
    lock(&sl.people.known).insert(id.to_string(), person.clone());
    lock(&sl.people.asked).remove(id);
    if available {
        availability::changed(sl, id).await;
    }
    if !renamed {
        return;
    }
    for chat in sl.chats_with_person(id) {
        sl.store.set_person(&chat, Some(&person.name), None).ok();
        sl.chat_changed(&chat).await;
    }
    for chat in sl.group_dms_with(id) {
        sync::name_group_dm(sl, &chat);
        sl.chat_changed(&chat).await;
    }
}
