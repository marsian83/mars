mod activity_row;
mod incoming;
mod marked;
mod membership;
mod messages;
mod person;
mod reaction;
mod settings;
#[cfg(test)]
mod tests;
mod typing;

use std::sync::Arc;

use log::debug;
use serde_json::Value;

use crate::lock::lock;
use crate::slack::sync::field;
use crate::slack::{Sl, availability, huddles, pins, replies};

const LOG_LENGTH: usize = 300;

const PASSED: [&str; 18] = [
    "huddle_invite",
    "huddle_invite_cancel",
    "desktop_notification",
    "mobile_in_app_notification",
    "badge_counts_updated",
    "member_joined_channel",
    "member_left_channel",
    "file_shared",
    "file_public",
    "file_created",
    "file_change",
    "file_deleted",
    "commands_changed",
    "bot_added",
    "bot_changed",
    "channel_created",
    "channel_history_changed",
    "channel_updated",
];

pub(super) async fn on_event(sl: &Arc<Sl>, event: &Value) {
    let kind = field(event, "type");
    match kind {
        "message" => messages::on_message_event(sl, event).await,
        "reaction_added" | "reaction_removed" => {
            reaction::on_reaction(sl, event, kind == "reaction_added").await;
        }
        "channel_marked" | "im_marked" | "group_marked" | "mpim_marked" => {
            marked::on_marked(sl, event).await;
        }
        "thread_marked" | "thread_subscribed" | "thread_unsubscribed" => {
            let following = (kind != "thread_marked").then_some(kind == "thread_subscribed");
            replies::on_subscription(sl, &event["subscription"], following).await;
        }
        "user_typing" => typing::on_typing(sl, event).await,
        "sh_room_join" | "sh_room_leave" | "sh_room_update" => on_huddle(sl, event).await,
        "pin_added" | "pin_removed" => pins::on_pin(sl, event, kind == "pin_added"),
        "star_added" | "star_removed" => {
            messages::on_star(sl, event, kind == "star_added").await;
        }
        "subteam_created" | "subteam_updated" | "subteam_members_changed" => {
            lock(&sl.groups).forget();
        }
        "presence_change" => availability::on_presence(sl, event).await,
        "manual_presence_change" => availability::on_manual_presence(sl, event).await,
        "dnd_updated" | "dnd_updated_user" => availability::on_dnd(sl, event).await,
        "user_change" | "user_profile_changed" | "user_status_changed" | "user_huddle_changed" => {
            person::on_person_changed(sl, event).await;
        }
        "user_invalidated" => person::on_invalidated(sl, event).await,
        "emoji_changed" => settings::on_emoji_changed(sl),
        "channel_joined" | "group_joined" | "mpim_joined" | "im_created" => {
            membership::on_joined(sl, event).await;
        }
        "im_open" | "mpim_open" => membership::on_opened(sl, event, kind == "im_open").await,
        "channel_left" | "group_left" | "channel_archive" | "group_archive" | "channel_deleted"
        | "group_deleted" | "im_close" | "mpim_close" => membership::on_removed(sl, event).await,
        "channel_rename" | "group_rename" => membership::on_renamed(sl, event).await,
        "pref_change" => settings::on_pref_change(sl, event).await,
        "subteam_self_added" | "subteam_self_removed" => {
            settings::on_own_group_changed(sl, event, kind == "subteam_self_added");
        }
        kind if PASSED.contains(&kind) => {}
        kind => note_unknown(sl, kind, event),
    }
}

async fn on_huddle(sl: &Arc<Sl>, event: &Value) {
    for chat in huddles::from_event(sl, event) {
        sl.chat_changed(&chat).await;
    }
}

fn note_unknown(sl: &Sl, kind: &str, event: &Value) {
    if lock(&sl.unknown_events).insert(kind.to_string()) {
        debug!("an event not read here: {kind}: {}", shortened(event));
    }
}

fn shortened(value: &Value) -> String {
    let text = value.to_string();
    if text.len() <= LOG_LENGTH {
        text
    } else {
        format!("{}…", &text[..text.floor_char_boundary(LOG_LENGTH)])
    }
}
