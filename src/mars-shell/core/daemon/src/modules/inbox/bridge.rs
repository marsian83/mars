use std::collections::HashMap;

use serde_json::{Map, Value, json};
use thiserror::Error;
use zbus::Connection;
use zbus::proxy::MethodFlags;
use zbus::zvariant::{DynamicDeserialize, DynamicType, OwnedValue};

use crate::mailbox::CmdError;
use crate::util::bus_json::json_of;

#[derive(Debug, Error)]
pub(super) enum BridgeError {
    #[error("argument {index} must be a string, not {found}")]
    NotString { index: usize, found: String },
    #[error("argument {0} must be a whole number (u)")]
    NotU32(usize),
    #[error("argument {0} must be a whole number (x)")]
    NotI64(usize),
    #[error("argument {0} must be true or false")]
    NotBool(usize),
    #[error("argument {0} must be a number (d)")]
    NotNumber(usize),
    #[error("argument {0} must be a list of strings")]
    NotStrings(usize),
    #[error("no answer")]
    NoAnswer,
    #[error("{0}")]
    Method(String),
    #[error("{0}")]
    Bus(#[from] zbus::Error),
    #[error("{0} isn't a method core calls")]
    UnknownMethod(String),
    #[error("{0} isn't there")]
    ServiceMissing(String),
}

const FETCH_STOPPED: &str = "stopped";

impl BridgeError {
    pub(super) fn is_fetch_stopped(&self) -> bool {
        matches!(self, BridgeError::Method(why) if why == FETCH_STOPPED)
    }
}

pub(super) const PATH: &str = "/org/mars/Inbox";
pub(super) const IFACE: &str = "org.mars.Inbox1";

const READ: [&str; 24] = [
    "ListChats",
    "ListArchived",
    "Members",
    "GetChat",
    "ListMessages",
    "LinkPreview",
    "Search",
    "Starred",
    "Pins",
    "MessageInfo",
    "ChatInfo",
    "Topics",
    "Folders",
    "ListFolder",
    "MutedStatuses",
    "FindChats",
    "People",
    "ListReplies",
    "Workspaces",
    "Reactors",
    "Availability",
    "StatusChoices",
    "EmojiFile",
    "Browse",
];
pub(super) fn gate(method: &str, acting: Result<(), CmdError>) -> Result<(), CmdError> {
    if READ.contains(&method) {
        return Ok(());
    }
    acting
}

type Dict = HashMap<String, OwnedValue>;
type Dicts = Vec<Dict>;
type ChatMessagePairs = Vec<(String, Dict)>;

fn dict_json(d: &Dict) -> Value {
    Value::Object(d.iter().map(|(k, v)| (k.clone(), json_of(v))).collect())
}

fn dicts_json(rows: &[Dict]) -> Value {
    Value::Array(rows.iter().map(dict_json).collect())
}

fn chat_message_pairs(rows: &[(String, Dict)]) -> Value {
    Value::Array(
        rows.iter()
            .map(|(chat, message)| json!([chat, dict_json(message)]))
            .collect(),
    )
}

async fn call<B, R>(conn: &Connection, bus: &str, method: &str, body: &B) -> Result<R, BridgeError>
where
    B: serde::Serialize + DynamicType,
    R: for<'d> DynamicDeserialize<'d>,
{
    let proxy = crate::util::objmgr::plain(conn, bus, PATH, IFACE).await?;
    match proxy
        .call_with_flags::<_, B, R>(method, MethodFlags::NoAutoStart.into(), body)
        .await
    {
        Ok(Some(r)) => Ok(r),
        Ok(None) => Err(BridgeError::NoAnswer),
        Err(zbus::Error::MethodError(_, Some(msg), _)) => Err(BridgeError::Method(msg)),
        Err(e) => Err(BridgeError::Bus(e)),
    }
}

fn arg_str(args: &[Value], i: usize) -> Result<String, BridgeError> {
    match args.get(i) {
        Some(Value::String(s)) => Ok(s.clone()),
        other => Err(BridgeError::NotString {
            index: i,
            found: other.map_or("nothing".into(), ToString::to_string),
        }),
    }
}

fn arg_u32(args: &[Value], i: usize) -> Result<u32, BridgeError> {
    args.get(i)
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .ok_or(BridgeError::NotU32(i))
}

fn arg_bool(args: &[Value], i: usize) -> Result<bool, BridgeError> {
    args.get(i)
        .and_then(Value::as_bool)
        .ok_or(BridgeError::NotBool(i))
}

fn arg_f64(args: &[Value], i: usize) -> Result<f64, BridgeError> {
    args.get(i)
        .and_then(Value::as_f64)
        .ok_or(BridgeError::NotNumber(i))
}

fn arg_strings(args: &[Value], i: usize) -> Result<Vec<String>, BridgeError> {
    args.get(i)
        .and_then(Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .map(|item| item.as_str().map(String::from))
                .collect()
        })
        .ok_or(BridgeError::NotStrings(i))
}

fn arg_i64(args: &[Value], i: usize) -> Result<i64, BridgeError> {
    args.get(i)
        .and_then(Value::as_i64)
        .ok_or(BridgeError::NotI64(i))
}

pub(super) async fn call_json(
    conn: &Connection,
    bus: &str,
    method: &str,
    args: &[Value],
) -> Result<Value, BridgeError> {
    let text = |i| arg_str(args, i);
    let count = |i| arg_u32(args, i);
    let number = |i| arg_i64(args, i);
    Ok(match method {
        "ListChats" => {
            dicts_json(&call::<_, Dicts>(conn, bus, method, &(count(0)?, text(1)?)).await?)
        }
        "ListArchived" => dicts_json(&call::<_, Dicts>(conn, bus, method, &(count(0)?,)).await?),
        "Starred" => chat_message_pairs(
            &call::<_, ChatMessagePairs>(conn, bus, method, &(count(0)?,)).await?,
        ),
        "Members" | "Pins" => {
            json!(call::<_, Vec<(String, String)>>(conn, bus, method, &(text(0)?,)).await?)
        }
        "GetChat" | "ChatInfo" | "LinkPreview" => {
            dict_json(&call::<_, Dict>(conn, bus, method, &(text(0)?,)).await?)
        }
        "ListMessages" => dicts_json(
            &call::<_, Dicts>(conn, bus, method, &(text(0)?, number(1)?, count(2)?)).await?,
        ),
        "Search" => chat_message_pairs(
            &call::<_, ChatMessagePairs>(conn, bus, method, &(text(0)?, text(1)?, count(2)?))
                .await?,
        ),
        "MessageInfo" => json!(
            call::<_, Vec<(String, String, i64, i64, i64)>>(
                conn,
                bus,
                method,
                &(text(0)?, text(1)?)
            )
            .await?
        ),
        "Topics" => {
            json!(call::<_, Vec<(u32, String, u32)>>(conn, bus, method, &(text(0)?,)).await?)
        }
        "Folders" => json!(call::<_, Vec<(u32, String, u32)>>(conn, bus, method, &()).await?),
        "ListFolder" => {
            dicts_json(&call::<_, Dicts>(conn, bus, method, &(count(0)?, count(1)?)).await?)
        }
        "MutedStatuses" => json!(call::<_, Vec<String>>(conn, bus, method, &()).await?),
        "Media" | "MediaAsked" | "Original" => {
            json!(call::<_, String>(conn, bus, method, &(text(0)?, text(1)?)).await?)
        }
        "Attachment" => {
            json!(call::<_, String>(conn, bus, method, &(text(0)?, text(1)?, count(2)?)).await?)
        }
        "Stream" => {
            json!(call::<_, (String, bool, bool)>(conn, bus, method, &(text(0)?, text(1)?)).await?)
        }
        "ViewingTopic" => {
            call::<_, ()>(conn, bus, method, &(text(0)?, count(1)?)).await?;
            Value::Null
        }
        other => return mail_call_json(conn, bus, other, args).await,
    })
}

async fn mail_call_json(
    conn: &Connection,
    bus: &str,
    method: &str,
    args: &[Value],
) -> Result<Value, BridgeError> {
    let text = |i| arg_str(args, i);
    let flag = |i| arg_bool(args, i);
    let count = |i| arg_u32(args, i);
    let strings = |i| arg_strings(args, i);
    Ok(match method {
        "FindChats" => {
            dicts_json(&call::<_, Dicts>(conn, bus, method, &(text(0)?, count(1)?)).await?)
        }
        "People" => json!(
            call::<_, Vec<(String, String)>>(conn, bus, method, &(text(0)?, count(1)?)).await?
        ),
        "Draft" => dict_json(&call::<_, Dict>(conn, bus, method, &(text(0)?,)).await?),
        "SaveDraft" => {
            let draft = (
                text(0)?,
                text(1)?,
                flag(2)?,
                strings(3)?,
                strings(4)?,
                strings(5)?,
                text(6)?,
                text(7)?,
                strings(8)?,
            );
            json!(call::<_, String>(conn, bus, method, &draft).await?)
        }
        "Compose" => {
            let mail = (
                strings(0)?,
                strings(1)?,
                strings(2)?,
                text(3)?,
                text(4)?,
                strings(5)?,
                text(6)?,
            );
            json!(call::<_, String>(conn, bus, method, &mail).await?)
        }
        "Label" => {
            call::<_, ()>(conn, bus, method, &(text(0)?, text(1)?, flag(2)?)).await?;
            Value::Null
        }
        "DropDraft" => {
            call::<_, ()>(conn, bus, method, &(text(0)?,)).await?;
            Value::Null
        }
        other => return workspace_call_json(conn, bus, other, args).await,
    })
}

async fn workspace_call_json(
    conn: &Connection,
    bus: &str,
    method: &str,
    args: &[Value],
) -> Result<Value, BridgeError> {
    let text = |i| arg_str(args, i);
    let flag = |i| arg_bool(args, i);
    Ok(match method {
        "ListReplies" => {
            let page = (text(0)?, text(1)?, arg_i64(args, 2)?, arg_u32(args, 3)?);
            dicts_json(&call::<_, Dicts>(conn, bus, method, &page).await?)
        }
        "SendReply" => {
            let reply = (text(0)?, text(1)?, text(2)?, flag(3)?);
            json!(call::<_, String>(conn, bus, method, &reply).await?)
        }
        "SendReplyFile" => {
            let reply = (text(0)?, text(1)?, text(2)?, text(3)?, flag(4)?);
            json!(call::<_, String>(conn, bus, method, &reply).await?)
        }
        "Workspaces" => {
            json!(call::<_, Vec<(String, String, String, String)>>(conn, bus, method, &()).await?)
        }
        "Reactors" => json!(
            call::<_, Vec<(String, Vec<String>)>>(conn, bus, method, &(text(0)?, text(1)?)).await?
        ),
        "Availability" => {
            let people = (arg_strings(args, 0)?,);
            let known = call::<_, HashMap<String, Dict>>(conn, bus, method, &people).await?;
            Value::Object(
                known
                    .iter()
                    .map(|(p, a)| (p.clone(), dict_json(a)))
                    .collect(),
            )
        }
        "StatusChoices" => {
            json!(call::<_, Vec<(String, String, String, i64)>>(conn, bus, method, &()).await?)
        }
        "EmojiFile" => json!(call::<_, String>(conn, bus, method, &(text(0)?,)).await?),
        other => return channel_call_json(conn, bus, other, args).await,
    })
}

async fn channel_call_json(
    conn: &Connection,
    bus: &str,
    method: &str,
    args: &[Value],
) -> Result<Value, BridgeError> {
    let text = |i| arg_str(args, i);
    let time = |i| arg_i64(args, i);
    Ok(match method {
        "Browse" => {
            dicts_json(&call::<_, Dicts>(conn, bus, method, &(text(0)?, arg_u32(args, 1)?)).await?)
        }
        "CreateChannel" => {
            let channel = (text(0)?, arg_bool(args, 1)?, text(2)?);
            json!(call::<_, String>(conn, bus, method, &channel).await?)
        }
        "ScheduleSend" => {
            let scheduled = (text(0)?, text(1)?, text(2)?, time(3)?);
            json!(call::<_, String>(conn, bus, method, &scheduled).await?)
        }
        "HuddleLink" => json!(call::<_, String>(conn, bus, method, &(text(0)?,)).await?),
        "Join" => {
            call::<_, ()>(conn, bus, method, &(text(0)?,)).await?;
            Value::Null
        }
        "Reschedule" => {
            call::<_, ()>(conn, bus, method, &(text(0)?, time(1)?)).await?;
            Value::Null
        }
        "DescribeGroup" => {
            call::<_, ()>(conn, bus, method, &(text(0)?, text(1)?, text(2)?)).await?;
            Value::Null
        }
        other => return acting_call_json(conn, bus, other, args).await,
    })
}

async fn acting_call_json(
    conn: &Connection,
    bus: &str,
    method: &str,
    args: &[Value],
) -> Result<Value, BridgeError> {
    let text = |i| arg_str(args, i);
    let flag = |i| arg_bool(args, i);
    let count = |i| arg_u32(args, i);
    let named = match method {
        "SendText" => {
            call::<_, String>(conn, bus, method, &(text(0)?, text(1)?, text(2)?, flag(3)?)).await
        }
        "Forward" | "SendFile" => {
            call::<_, String>(conn, bus, method, &(text(0)?, text(1)?, text(2)?)).await
        }
        "SendContact" | "PostStatusFile" => {
            call::<_, String>(conn, bus, method, &(text(0)?, text(1)?)).await
        }
        "InviteLink" => call::<_, String>(conn, bus, method, &(text(0)?, flag(1)?)).await,
        "Reply" => {
            let reply = (
                text(0)?,
                text(1)?,
                text(2)?,
                flag(3)?,
                arg_strings(args, 4)?,
            );
            call::<_, String>(conn, bus, method, &reply).await
        }
        "StopRecording" => call::<_, String>(conn, bus, method, &(flag(0)?,)).await,
        "PostStatus" => call::<_, String>(conn, bus, method, &(text(0)?, count(1)?)).await,
        "Press" => {
            call::<_, String>(
                conn,
                bus,
                method,
                &(text(0)?, text(1)?, count(2)?, count(3)?),
            )
            .await
        }
        "SendPoll" => {
            call::<_, String>(
                conn,
                bus,
                method,
                &(text(0)?, text(1)?, arg_strings(args, 2)?, count(3)?),
            )
            .await
        }
        "SendPlace" => {
            let place = (
                text(0)?,
                arg_f64(args, 1)?,
                arg_f64(args, 2)?,
                text(3)?,
                text(4)?,
            );
            call::<_, String>(conn, bus, method, &place).await
        }
        other => return told_call_json(conn, bus, other, args).await,
    };
    Ok(json!(named?))
}

async fn told_call_json(
    conn: &Connection,
    bus: &str,
    method: &str,
    args: &[Value],
) -> Result<Value, BridgeError> {
    let text = |i| arg_str(args, i);
    let flag = |i| arg_bool(args, i);
    match method {
        "React" | "Edit" | "ChangeMember" => {
            call::<_, ()>(conn, bus, method, &(text(0)?, text(1)?, text(2)?)).await
        }
        "MarkRead" | "MoreHistory" | "Viewing" | "ViewStatus" | "Record" | "Leave"
        | "MarkUnread" | "StartCall" | "StartVideoCall" | "DeleteStatus" | "AddToCall"
        | "CallReact" | "Password" | "ChooseWorkspace" => {
            call::<_, ()>(conn, bus, method, &(text(0)?,)).await
        }
        "MuteStatus" | "Pin" | "Archive" | "Block" => {
            call::<_, ()>(conn, bus, method, &(text(0)?, flag(1)?)).await
        }
        "Delete" | "Star" | "Follow" => {
            call::<_, ()>(conn, bus, method, &(text(0)?, text(1)?, flag(2)?)).await
        }
        "Typing" | "Played" | "SignIn" | "MarkRepliesRead" | "ViewingReplies" | "CancelMedia" => {
            call::<_, ()>(conn, bus, method, &(text(0)?, text(1)?)).await
        }
        "MuteChat" => call::<_, ()>(conn, bus, method, &(text(0)?, arg_i64(args, 1)?)).await,
        "Watch" => call::<_, ()>(conn, bus, method, &(arg_strings(args, 0)?,)).await,
        "SetPresence" => call::<_, ()>(conn, bus, method, &(flag(0)?,)).await,
        "PauseNotifications" => call::<_, ()>(conn, bus, method, &(arg_u32(args, 0)?,)).await,
        "SetStatus" => {
            let status = (text(0)?, text(1)?, arg_i64(args, 2)?);
            call::<_, ()>(conn, bus, method, &status).await
        }
        "SetExpiration" => call::<_, ()>(conn, bus, method, &(text(0)?, arg_u32(args, 1)?)).await,
        "PinMessage" => {
            call::<_, ()>(conn, bus, method, &(text(0)?, text(1)?, arg_u32(args, 2)?)).await
        }
        "Vote" => {
            call::<_, ()>(
                conn,
                bus,
                method,
                &(text(0)?, text(1)?, arg_strings(args, 2)?),
            )
            .await
        }
        "Mute" | "Camera" | "ShareScreen" | "RaiseHand" => {
            call::<_, ()>(conn, bus, method, &(flag(0)?,)).await
        }
        "Answer" | "HangUp" | "Logout" => call::<_, ()>(conn, bus, method, &()).await,
        other => return Err(BridgeError::UnknownMethod(other.to_string())),
    }?;
    Ok(Value::Null)
}

pub(super) fn rows(v: Value) -> Vec<Map<String, Value>> {
    match v {
        Value::Array(a) => a
            .into_iter()
            .filter_map(|r| match r {
                Value::Object(o) => Some(o),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

pub(super) fn signal_args(msg: &zbus::Message) -> Option<Vec<Value>> {
    let member = msg.header().member()?.to_string();
    let body = msg.body();
    Some(match member.as_str() {
        "Message" | "Availability" => {
            let (first, dict): (String, Dict) = body.deserialize().ok()?;
            vec![first.into(), dict_json(&dict)]
        }
        "ChatChanged" => {
            let chat: Dict = body.deserialize().ok()?;
            vec![dict_json(&chat)]
        }
        "Status" => {
            let (chat, message, status): (String, String, u32) = body.deserialize().ok()?;
            vec![chat.into(), message.into(), status.into()]
        }
        "Deleted" | "CallReaction" | "OpenReplies" => {
            let (chat, message): (String, String) = body.deserialize().ok()?;
            vec![chat.into(), message.into()]
        }
        "History" | "Open" => {
            let chat: String = body.deserialize().ok()?;
            vec![chat.into()]
        }
        "Progress" => {
            let (chat, message, done, total): (String, String, u64, u64) =
                body.deserialize().ok()?;
            vec![chat.into(), message.into(), done.into(), total.into()]
        }
        "Checked" => {
            let (chat, message, checked): (String, String, u64) = body.deserialize().ok()?;
            vec![chat.into(), message.into(), checked.into()]
        }
        "Activity" => {
            let (chat, who, what): (String, String, String) = body.deserialize().ok()?;
            vec![chat.into(), who.into(), what.into()]
        }
        "Presence" => {
            let (chat, online, at): (String, bool, i64) = body.deserialize().ok()?;
            vec![chat.into(), online.into(), at.into()]
        }
        _ => return None,
    })
}
