use crate::clock::unix_now;
use anyhow::{Result, anyhow, bail};
use whatsapp_rust::prelude::*;
use whatsapp_rust::wacore_binary::JidExt;
use whatsapp_rust::{
    GroupDescription, GroupParticipant, GroupSubject, ParticipantType, PreviousDescription,
    ProfilePictureRequest, ProfilePictureTarget, ProfilePictureType,
};

use super::media::cached_picture;
use super::{LOOKUP, Wa, is_group};
use crate::store::{ChatInfo, Message, phone};

fn parse(chat: &str) -> Result<Jid> {
    chat.parse().map_err(|e| anyhow!("bad chat id {chat}: {e}"))
}

async fn timed<T, E: std::fmt::Display>(
    what: &str,
    f: impl Future<Output = Result<T, E>>,
) -> Result<T> {
    tokio::time::timeout(LOOKUP, f)
        .await
        .map_err(|_| anyhow!("{what} didn't come"))?
        .map_err(|e| anyhow!("{e}"))
}

async fn full_picture(wa: &Wa, client: &Client, who: &Jid) -> String {
    let path = wa.pictures.join(format!(
        "{}.full.jpg",
        who.to_non_ad_string().replace(['@', '.', ':'], "_")
    ));
    let target = if who.is_group() {
        ProfilePictureTarget::Group(who)
    } else {
        ProfilePictureTarget::Contact(who)
    };
    let request = ProfilePictureRequest::new(target, ProfilePictureType::Full);
    let Ok(Ok(found)) = tokio::time::timeout(LOOKUP, client.pictures().lookup(request)).await
    else {
        return String::new();
    };
    let Some(url) = found.found().map(|picture| picture.url.clone()) else {
        return String::new();
    };
    let fetch = tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
        Ok(ureq::get(&url).call()?.body_mut().read_to_vec()?)
    });
    match tokio::time::timeout(LOOKUP, fetch).await {
        Ok(Ok(Ok(bytes))) if std::fs::write(&path, &bytes).is_ok() => {
            path.to_string_lossy().into_owned()
        }
        _ => String::new(),
    }
}

pub(super) async fn info(wa: &Wa, chat: &str) -> Result<ChatInfo> {
    let jid = parse(chat)?;
    let client = wa.client()?;
    let known = wa.store.chat(chat)?.unwrap_or_default();
    let mut out = ChatInfo {
        id: chat.to_string(),
        name: known.name,
        group: is_group(chat),
        expiration: wa.store.expiration(chat),
        ..ChatInfo::default()
    };
    out.picture = full_picture(wa, client, &jid).await;
    if out.group {
        group_details(wa, client, &jid, &mut out).await?;
    } else {
        person_details(wa, client, &jid, &mut out).await;
    }
    Ok(out)
}

async fn person_details(wa: &Wa, client: &Client, jid: &Jid, out: &mut ChatInfo) {
    if let Ok(mut found) = timed(
        "their details",
        client.contacts().get_user_info(std::slice::from_ref(jid)),
    )
    .await
        && let Some(user) = found.remove(jid).or_else(|| found.into_values().next())
    {
        out.about = user.status.unwrap_or_default();
        out.business = user.is_business;
        if let Some(pn) = user.pn_jid {
            out.number = phone(&pn.to_non_ad_string());
        }
    }
    if out.number.is_empty() {
        let canon = wa.canon_str(client, &out.id).await;
        if canon.ends_with("@s.whatsapp.net") {
            out.number = phone(&canon);
        }
    }
    if out.number.is_empty() && out.name.starts_with('+') {
        out.number.clone_from(&out.name);
    }
    out.blocked = client.blocking().is_blocked(jid).await.unwrap_or(false);
}

fn own_ids(client: &Client) -> Vec<String> {
    [client.pn(), client.lid()]
        .into_iter()
        .flatten()
        .map(|j| j.user_base().to_string())
        .collect()
}

async fn group_details(wa: &Wa, client: &Client, jid: &Jid, out: &mut ChatInfo) -> Result<()> {
    let meta = timed("the group's details", client.groups().fetch_metadata(jid)).await?;
    out.about = meta.description.clone().unwrap_or_default();
    out.created = i64::try_from(meta.creation_time.unwrap_or(0)).unwrap_or(i64::MAX);
    let own = own_ids(client);
    if let Some(creator) = meta.creator.as_ref() {
        out.creator = if own.iter().any(|o| o == creator.user_base()) {
            "you".to_string()
        } else {
            wa.store.name_of(
                &wa.canon_str(client, &creator.to_non_ad_string()).await,
                "",
                true,
            )
        };
    }
    out.announce = meta.is_announcement;
    out.locked = meta.is_locked;
    if let Some(ephemeral) = meta.ephemeral.as_ref() {
        out.expiration = ephemeral.expiration.unwrap_or(0);
        wa.store.set_expiration(&out.id, true, out.expiration).ok();
    }
    for member in &meta.participants {
        add_member(wa, client, &own, member, out).await;
    }
    out.members.sort_by_key(|(_, name, role, _)| {
        (
            role == "member",
            name.starts_with(['~', '+']),
            name.to_lowercase(),
        )
    });
    Ok(())
}

async fn add_member(
    wa: &Wa,
    client: &Client,
    own: &[String],
    member: &GroupParticipant,
    out: &mut ChatInfo,
) {
    let id = member.jid.to_non_ad_string();
    if member.jid.is_lid()
        && let Some(number) = &member.phone_number
    {
        wa.store.set_alias(&number.to_non_ad_string(), &id).ok();
    }
    let role = match member.participant_type {
        ParticipantType::SuperAdmin => "owner",
        ParticipantType::Admin => "admin",
        ParticipantType::Member => "member",
    };
    if own.iter().any(|o| o == member.jid.user_base()) {
        out.admin = role != "member";
        let picture = cached_picture(&wa.pictures, &id);
        out.members
            .push((id, "You".to_string(), format!("you {role}"), picture));
        return;
    }
    let canon = wa.canon_str(client, &id).await;
    let name = wa.store.name_of(&canon, "", true);
    let picture = cached_picture(&wa.pictures, &canon);
    out.members.push((id, name, role.to_string(), picture));
}

pub(super) async fn block(wa: &Wa, chat: &str, blocked: bool) -> Result<()> {
    let jid = parse(chat)?;
    if jid.is_group() {
        bail!("a group can't be blocked");
    }
    let client = wa.client()?;
    if blocked {
        timed("blocking", client.blocking().block(&jid)).await
    } else {
        timed("unblocking", client.blocking().unblock(&jid)).await
    }
}

pub(super) async fn leave(wa: &Wa, chat: &str) -> Result<()> {
    let jid = parse(chat)?;
    if !jid.is_group() {
        bail!("only a group can be left");
    }
    timed("leaving", wa.client()?.groups().leave(jid)).await
}

pub(super) async fn invite_link(wa: &Wa, chat: &str, reset: bool) -> Result<String> {
    timed(
        "the link",
        wa.client()?.groups().get_invite_link(parse(chat)?, reset),
    )
    .await
}

pub(super) fn notice_id(what: &str) -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!(
        "notice-{what}-{nanos}-{}",
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

pub(super) fn timer_notice(who: &str, seconds: u32) -> String {
    if seconds == 0 {
        return format!("{who} turned off disappearing messages");
    }
    let length = match seconds {
        86400 => "24 hours".to_string(),
        s if s % 86400 == 0 => format!("{} days", s / 86400),
        s => format!("{} hours", (s / 3600).max(1)),
    };
    format!("{who} turned on disappearing messages: {length}")
}

pub(super) async fn set_expiration(wa: &Wa, chat: &str, seconds: u32) -> Result<()> {
    let jid = parse(chat)?;
    let client = wa.client()?;
    if jid.is_group() {
        timed("the setting", client.groups().set_ephemeral(jid, seconds)).await?;
    } else {
        timed(
            "the setting",
            client.set_chat_disappearing_timer(jid, seconds),
        )
        .await?;
    }
    wa.store.set_expiration(chat, is_group(chat), seconds)?;
    let ts = unix_now();
    let id = notice_id("timer");
    let text = timer_notice("You", seconds);
    let notice = Message {
        chat,
        id: &id,
        sender: "",
        sender_name: "",
        from_me: true,
        ts,
        kind: "notice",
        text: &text,
        quoted: "",
        quoted_id: "",
        status: crate::store::status::SENT,
        raw: None,
    };
    wa.store.add_message(notice, is_group(chat), true)?;
    if let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(chat, &id)) {
        bus.message(chat, shown).await;
    }
    Ok(())
}

pub(super) async fn change_member(wa: &Wa, chat: &str, member: &str, what: &str) -> Result<()> {
    let jid = parse(chat)?;
    let who = [parse(member)?];
    let groups = wa.client()?.groups();
    match what {
        "remove" => timed("removing", groups.remove_participants(jid, &who))
            .await
            .map(|_| ()),
        "admin" => timed("the change", groups.promote_participants(jid, &who))
            .await
            .map(|_| ()),
        "member" => timed("the change", groups.demote_participants(jid, &who))
            .await
            .map(|_| ()),
        _ => bail!("unknown change {what:?}"),
    }
}

pub(super) async fn describe_group(
    wa: &Wa,
    chat: &str,
    subject: &str,
    description: &str,
) -> Result<()> {
    let jid = parse(chat)?;
    let groups = wa.client()?.groups();
    let subject = subject.trim();
    if !subject.is_empty() {
        let subject = GroupSubject::new(subject).map_err(|e| anyhow!("{e}"))?;
        timed("the name", groups.set_subject(jid.clone(), subject)).await?;
    }
    let description = description.trim();
    let description = if description.is_empty() {
        None
    } else {
        Some(GroupDescription::new(description).map_err(|e| anyhow!("{e}"))?)
    };
    timed(
        "the description",
        groups.set_description(jid, description, PreviousDescription::Resolve),
    )
    .await
}
