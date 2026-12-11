use std::fs::File;
use std::io;
use std::os::fd::FromRawFd;
use std::os::fd::OwnedFd;
use std::os::fd::RawFd;
use std::os::unix::net::UnixStream;

use mars_link_core::Carrier;
use mars_link_core::Group;
use mars_link_core::JoinFailed;
use mars_link_core::LinkFailed;
use mars_link_core::NodeHandle;
use mars_link_core::Notice;
use mars_link_core::Stopped;
use mars_link_files::ClipboardCopy;
use mars_link_files::FileInfo;
use mars_link_files::Outcome;
use mars_link_files::Purpose;
use mars_link_files::ReadyFiles;
use mars_link_files::Refusal;
use mars_link_files::TransferEvent;
use mars_link_files::TransferId;
use mars_link_files::Transfers;
use mars_link_proto::BLUETOOTH_PSM;
use mars_link_proto::PairingCode;
use mars_link_proto::PairingCodeError;
use mars_link_proto::PublicKey;
use serde::Deserialize;
use serde_json::Value;
use serde_json::json;

use crate::accessory_stream::AccessoryStream;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Request {
    PublicKey,
    Devices,
    ReadCode {
        code: String,
    },
    Join {
        code: String,
        #[serde(default)]
        description: Option<Value>,
    },
    OpenCable {
        fd: RawFd,
        laptop: String,
    },
    OfferJoinCarrier {
        fd: RawFd,
    },
    JoinReaching,
    BluetoothChannel,
    OpenBluetooth {
        fd: RawFd,
        laptop: String,
    },
    Send {
        device: String,
        message: String,
    },
    Forget {
        device: String,
    },
    NetworksChanged {
        #[serde(default)]
        place: Option<String>,
    },
    LookNow {
        #[serde(default)]
        place: Option<String>,
    },
    SendFiles {
        device: String,
        files: Vec<OfferedFile>,
        #[serde(default)]
        clipboard: Option<ClipboardCopy>,
    },
    AcceptFiles {
        transfer: TransferId,
        fds: Vec<RawFd>,
    },
    RefuseFiles {
        transfer: TransferId,
        free: Option<u64>,
    },
    CancelTransfer {
        transfer: TransferId,
    },
}

#[derive(Deserialize)]
struct OfferedFile {
    name: String,
    size: u64,
    #[serde(default)]
    mime: String,
    fd: RawFd,
}

#[derive(Debug, thiserror::Error)]
enum Failed {
    #[error("not a request: {0}")]
    BadRequest(#[from] serde_json::Error),
    #[error("not a device key: {0}")]
    BadKey(String),
    #[error("not a pairing code: {0}")]
    BadCode(#[from] PairingCodeError),
    #[error(transparent)]
    Stopped(#[from] Stopped),
    #[error(transparent)]
    Join(#[from] JoinFailed),
    #[error(transparent)]
    Link(#[from] LinkFailed),
    #[error("the accessory: {0}")]
    Accessory(#[from] io::Error),
    #[error("the Bluetooth channel: {0}")]
    Channel(io::Error),
    #[error("not a file descriptor: {0}")]
    BadFd(RawFd),
    #[error("{0} isn't linked")]
    NotLinked(String),
    #[error("a clipboard copy is one file")]
    NotOneClip,
}

pub(crate) async fn answer(node: &NodeHandle, files: &Transfers, request: &str) -> Value {
    match answer_request(node, files, request).await {
        Ok(value) => json!({ "ok": value }),
        Err(error) => failure(&error.to_string()),
    }
}

pub(crate) fn failure(reason: &str) -> Value {
    json!({ "error": reason })
}

async fn answer_request(
    node: &NodeHandle,
    files: &Transfers,
    request: &str,
) -> Result<Value, Failed> {
    Ok(match serde_json::from_str(request)? {
        Request::PublicKey => json!(node.public_key().to_string()),
        Request::Devices => json!(node.devices().await?),
        Request::ReadCode { code } => {
            let code: PairingCode = code.trim().parse()?;
            json!({
                "laptop": code.laptop.to_string(),
                "presence": code.laptop.presence_id().to_string(),
                "directGroup": code.group.map(Group::from),
            })
        }
        Request::OpenCable { fd, laptop } => json!(open_cable(node, fd, &laptop).await?),
        Request::OfferJoinCarrier { fd } => json!(node.offer_join_carrier(channel(fd)?).await?),
        Request::JoinReaching => json!(node.join_reaching().await?),
        Request::BluetoothChannel => json!(BLUETOOTH_PSM),
        Request::OpenBluetooth { fd, laptop } => json!(open_bluetooth(node, fd, &laptop).await?),
        Request::Join { code, description } => {
            let code: PairingCode = code.trim().parse()?;
            let description = description.map(|about| about.to_string().into_bytes());
            json!(
                node.join_described(code, description.unwrap_or_default())
                    .await??
            )
        }
        Request::Send { device, message } => {
            json!(
                node.send(device_key(&device)?, message.into_bytes())
                    .await?
            )
        }
        Request::Forget { device } => json!(node.forget(device_key(&device)?).await?),
        Request::NetworksChanged { place } => json!(node.networks_changed_in(place).await?),
        Request::LookNow { place } => {
            node.networks_changed_in(place).await?;
            json!(node.look_now().await?)
        }
        Request::SendFiles {
            device,
            files: offered,
            clipboard,
        } => {
            json!(
                send_files(node, files, &device, offered, clipboard)
                    .await?
                    .0
            )
        }
        Request::AcceptFiles { transfer, fds } => {
            let opened = owned_files(&fds)?;
            json!(files.accept(transfer, Box::new(ReadyFiles::new(opened))))
        }
        Request::RefuseFiles { transfer, free } => {
            let refusal = free.map_or(Refusal::Declined, |free| Refusal::NoSpace { free });
            json!(files.refuse(transfer, refusal))
        }
        Request::CancelTransfer { transfer } => json!(files.cancel(transfer)),
    })
}

async fn send_files(
    node: &NodeHandle,
    files: &Transfers,
    device: &str,
    offered: Vec<OfferedFile>,
    clipboard: Option<ClipboardCopy>,
) -> Result<TransferId, Failed> {
    let fds: Vec<RawFd> = offered.iter().map(|file| file.fd).collect();
    let opened = owned_files(&fds)?;
    let peer = device_key(device)?;
    let linked = node
        .device(device)
        .await?
        .is_some_and(|view| view.is_linked());
    if !linked {
        return Err(Failed::NotLinked(device.to_owned()));
    }
    let mut described: Vec<FileInfo> = offered
        .into_iter()
        .map(|file| FileInfo {
            name: file.name,
            size: file.size,
            mime: file.mime,
        })
        .collect();
    let sources = Box::new(ReadyFiles::new(opened));
    match clipboard {
        Some(copy) if described.len() == 1 => {
            Ok(files.send_clipboard(peer, described.remove(0), sources, copy))
        }
        Some(_) => Err(Failed::NotOneClip),
        None => Ok(files.send(peer, described, sources)),
    }
}

fn owned_files(fds: &[RawFd]) -> Result<Vec<File>, Failed> {
    if let Some(&bad) = fds.iter().find(|&&fd| fd < 0) {
        return Err(Failed::BadFd(bad));
    }
    fds.iter().map(|&fd| owned_fd(fd).map(File::from)).collect()
}

fn owned_fd(fd: RawFd) -> Result<OwnedFd, Failed> {
    if fd < 0 {
        return Err(Failed::BadFd(fd));
    }
    // SAFETY: the app detached this descriptor for this call alone; nothing else owns it.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

pub(crate) fn transfer_json(event: TransferEvent) -> Value {
    match event {
        TransferEvent::Offered {
            transfer,
            peer,
            files,
            purpose,
        } => json!({
            "kind": "fileOffer",
            "transfer": transfer,
            "device": peer.to_string(),
            "files": files,
            "app": if let Purpose::AppUpdate(app) = &purpose { Some(app) } else { None },
            "clipboard": if let Purpose::Clipboard(copy) = &purpose { Some(copy) } else { None },
        }),
        TransferEvent::Progress {
            transfer,
            done,
            total,
        } => {
            json!({ "kind": "transferProgress", "transfer": transfer, "done": done, "total": total })
        }
        TransferEvent::Saved {
            transfer, index, ..
        } => json!({ "kind": "fileSaved", "transfer": transfer, "index": index }),
        TransferEvent::Ended { transfer, outcome } => {
            let mut ended = json!({ "kind": "transferEnded", "transfer": transfer });
            let fields = match outcome {
                Outcome::Done => json!({ "outcome": "done" }),
                Outcome::Canceled { here } => json!({ "outcome": "canceled", "here": here }),
                Outcome::Refused(Refusal::NoSpace { free }) => {
                    json!({ "outcome": "refused", "free": free })
                }
                Outcome::Refused(Refusal::Declined) => json!({ "outcome": "refused" }),
                Outcome::Failed(failure) => {
                    json!({ "outcome": "failed", "reason": failure.to_string() })
                }
            };
            if let (Some(ended), Value::Object(fields)) = (ended.as_object_mut(), fields) {
                ended.extend(fields);
            }
            ended
        }
    }
}

fn device_key(device: &str) -> Result<PublicKey, Failed> {
    device
        .parse()
        .map_err(|_| Failed::BadKey(device.to_owned()))
}

pub(crate) fn notice_json(notice: Notice) -> Value {
    match notice {
        Notice::DevicesChanged => json!({ "kind": "devicesChanged" }),
        Notice::LinkReplaced(laptop) => {
            json!({ "kind": "linkReplaced", "device": laptop.to_string() })
        }
        Notice::PairingRequest { name, device, .. } => {
            json!({ "kind": "pairingRequest", "name": name, "device": device.to_string() })
        }
        Notice::PairingEnded => json!({ "kind": "pairingEnded" }),
        Notice::PairingCodeChanged { code } => {
            json!({ "kind": "pairingCodeChanged", "code": code })
        }
        Notice::Message { peer, message } => json!({
            "kind": "message",
            "device": peer.to_string(),
            "message": String::from_utf8_lossy(&message),
        }),
    }
}

async fn open_cable(node: &NodeHandle, fd: RawFd, laptop: &str) -> Result<String, Failed> {
    let accessory = owned_fd(fd)?;
    let laptop = device_key(laptop)?;
    let carrier = AccessoryStream::carrier(accessory)?;
    Ok(node.open_cable(carrier, laptop).await??.to_string())
}

async fn open_bluetooth(node: &NodeHandle, fd: RawFd, laptop: &str) -> Result<String, Failed> {
    let carrier = channel(fd)?;
    let laptop = device_key(laptop)?;
    Ok(node.open_bluetooth(carrier, laptop).await??.to_string())
}

fn channel(fd: RawFd) -> Result<Carrier, Failed> {
    let socket = UnixStream::from(owned_fd(fd)?);
    socket.set_nonblocking(true).map_err(Failed::Channel)?;
    let stream = tokio::net::UnixStream::from_std(socket).map_err(Failed::Channel)?;
    Ok(Box::new(stream))
}
