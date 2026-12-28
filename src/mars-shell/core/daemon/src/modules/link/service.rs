use std::time::Duration;

use futures_util::StreamExt;
use serde::Serialize;
use tokio::time;
use zbus::match_rule::Builder as MatchRuleBuilder;
use zbus::message::Type as MessageType;
use zbus::names::MemberName;
use zbus::proxy::MethodFlags;
use zbus::zvariant::{DynamicDeserialize, DynamicType};
use zbus::{Connection, MatchRule, Message, MessageStream};

use super::devices::Row;
use super::group::GroupState;
use super::info::Row as InfoRow;
use super::panel::CameraRow;
use super::preferences::Row as PreferencesRow;
use super::setup::SetupStatus;
use super::sound::{Row as SoundRow, Together};
use super::transfers::Row as TransferRow;
use crate::modules::arrangement::device_screen::ScreenRow;
use crate::modules::arrangement::pointers::{DisplayRow, FaceRow, PlaceRow, PointerRow};
use crate::util::bus_call::CallError;
use crate::util::name_owner::{self, Watched};
use crate::util::objmgr;

const NAME: &str = "org.mars.Link";
const PATH: &str = "/org/mars/Link";
const INTERFACE: &str = "org.mars.Link1";
const ANSWER_LIMIT: Duration = Duration::from_secs(5);
const PAIRING_LIMIT: Duration = Duration::from_secs(20);
const QUEUED_SIGNALS: usize = 64;

#[derive(Clone)]
pub struct Service {
    proxy: zbus::Proxy<'static>,
}

impl Service {
    pub async fn new(connection: &Connection) -> zbus::Result<Service> {
        let proxy = objmgr::plain(connection, NAME, PATH, INTERFACE).await?;
        Ok(Service { proxy })
    }

    async fn call<B, R>(&self, method: &str, body: &B, within: Duration) -> Result<R, CallError>
    where
        B: Serialize + DynamicType,
        R: for<'d> DynamicDeserialize<'d> + Default,
    {
        let flags = MethodFlags::NoAutoStart.into();
        let answer = self.proxy.call_with_flags::<_, B, R>(method, flags, body);
        let reply = time::timeout(within, answer)
            .await
            .map_err(|_| CallError::TimedOut(within))??;
        Ok(reply.unwrap_or_default())
    }

    pub async fn devices(&self) -> Result<Vec<Row>, CallError> {
        self.call("Devices", &(), ANSWER_LIMIT).await
    }

    pub async fn start_pairing(&self) -> Result<String, CallError> {
        self.call("StartPairing", &(), PAIRING_LIMIT).await
    }

    pub async fn start_setup(&self) -> Result<String, CallError> {
        self.call("StartSetup", &(), PAIRING_LIMIT).await
    }

    pub async fn stop_setup(&self) -> Result<(), CallError> {
        self.call("StopSetup", &(), ANSWER_LIMIT).await
    }

    pub async fn setup(&self) -> Result<SetupStatus, CallError> {
        self.call("Setup", &(), ANSWER_LIMIT).await
    }

    pub async fn group_state(&self) -> Result<GroupState, CallError> {
        self.call("GroupState", &(), ANSWER_LIMIT).await
    }

    pub async fn answer_pairing(&self, accept: bool) -> Result<bool, CallError> {
        self.call("AnswerPairing", &(accept,), ANSWER_LIMIT).await
    }

    pub async fn cancel_pairing(&self) -> Result<(), CallError> {
        self.call("CancelPairing", &(), ANSWER_LIMIT).await
    }

    pub async fn pairing_closes_at(&self) -> u64 {
        self.call("PairingClosesAt", &(), ANSWER_LIMIT)
            .await
            .unwrap_or_default()
    }

    pub async fn sound(&self) -> Result<Vec<SoundRow>, CallError> {
        self.call("Sound", &(), ANSWER_LIMIT).await
    }

    pub async fn together(&self) -> Result<Together, CallError> {
        self.call("Together", &(), ANSWER_LIMIT).await
    }

    pub async fn set_together(&self, sinks: &[String], description: &str) -> Result<(), CallError> {
        self.call("SetTogether", &(sinks, description), ANSWER_LIMIT)
            .await
    }

    pub async fn forget(&self, id: &str) -> Result<bool, CallError> {
        self.call("Forget", &(id,), ANSWER_LIMIT).await
    }

    pub async fn set_opens_links(&self, id: &str, on: bool) -> Result<bool, CallError> {
        self.call("SetOpensLinks", &(id, on), ANSWER_LIMIT).await
    }

    pub async fn set_shows_notifications(&self, id: &str, on: bool) -> Result<bool, CallError> {
        self.call("SetShowsNotifications", &(id, on), ANSWER_LIMIT)
            .await
    }

    pub async fn rename(&self, id: &str, name: &str) -> Result<bool, CallError> {
        self.call("Rename", &(id, name), ANSWER_LIMIT).await
    }

    pub async fn preferences(&self) -> Result<PreferencesRow, CallError> {
        self.call("Preferences", &(), ANSWER_LIMIT).await
    }

    pub async fn set_shares_copies(&self, on: bool) -> Result<(), CallError> {
        self.call("SetSharesCopies", &(on,), ANSWER_LIMIT).await
    }

    pub async fn set_direct_wifi(&self, on: bool) -> Result<(), CallError> {
        self.call("SetDirectWifi", &(on,), ANSWER_LIMIT).await
    }

    pub async fn set_received_folder(&self, folder: &str) -> Result<(), CallError> {
        self.call("SetReceivedFolder", &(folder,), ANSWER_LIMIT)
            .await
    }

    pub async fn ping(&self, id: &str) -> Result<bool, CallError> {
        self.call("Ping", &(id,), ANSWER_LIMIT).await
    }

    pub async fn ring(&self, id: &str, on: bool) -> Result<bool, CallError> {
        self.call("Ring", &(id, on), ANSWER_LIMIT).await
    }

    pub async fn rings(&self) -> Result<Vec<(String, bool)>, CallError> {
        self.call("Rings", &(), ANSWER_LIMIT).await
    }

    pub async fn look_now(&self) -> Result<(), CallError> {
        self.call("LookNow", &(), ANSWER_LIMIT).await
    }

    pub async fn transfers(&self) -> Result<Vec<TransferRow>, CallError> {
        self.call("Transfers", &(), ANSWER_LIMIT).await
    }

    pub async fn send_files(&self, key: &str, paths: &[String]) -> Result<u64, CallError> {
        self.call("SendFiles", &(key, paths), ANSWER_LIMIT).await
    }

    pub async fn send_text(&self, key: &str, text: &str) -> Result<bool, CallError> {
        self.call("SendText", &(key, text), ANSWER_LIMIT).await
    }

    pub async fn open_url(&self, key: &str, url: &str) -> Result<bool, CallError> {
        self.call("OpenUrl", &(key, url), ANSWER_LIMIT).await
    }

    pub async fn cancel_transfer(&self, id: u64) -> Result<bool, CallError> {
        self.call("CancelTransfer", &(id,), ANSWER_LIMIT).await
    }

    pub async fn device_info(&self) -> Result<Vec<InfoRow>, CallError> {
        self.call("DeviceInfo", &(), ANSWER_LIMIT).await
    }

    pub async fn ask_device_info(&self) -> Result<(), CallError> {
        self.call("AskDeviceInfo", &(), ANSWER_LIMIT).await
    }

    pub async fn cameras(&self) -> Result<Vec<CameraRow>, CallError> {
        self.call("Cameras", &(), ANSWER_LIMIT).await
    }

    pub async fn set_camera_offered(&self, key: &str, on: bool) -> Result<(), CallError> {
        self.call("SetCameraOffered", &(key, on), ANSWER_LIMIT)
            .await
    }

    pub async fn set_camera_lens(&self, key: &str, lens: &str) -> Result<(), CallError> {
        self.call("SetCameraLens", &(key, lens), ANSWER_LIMIT).await
    }

    pub async fn microphone_source(&self) -> Result<String, CallError> {
        self.call("MicrophoneSource", &(), ANSWER_LIMIT).await
    }

    pub async fn set_microphone_source(&self, key: &str) -> Result<(), CallError> {
        self.call("SetMicrophoneSource", &(key,), ANSWER_LIMIT)
            .await
    }

    pub async fn set_speaker(&self, key: &str, on: bool) -> Result<bool, CallError> {
        self.call("SetSpeaker", &(key, on), ANSWER_LIMIT).await
    }

    pub async fn set_display(&self, key: &str, on: bool) -> Result<(), CallError> {
        self.call("SetDisplay", &(key, on), ANSWER_LIMIT).await
    }

    pub async fn pointers(&self) -> Result<Vec<PointerRow>, CallError> {
        self.call("Pointers", &(), ANSWER_LIMIT).await
    }

    pub async fn screens(&self) -> Result<Vec<(String, ScreenRow)>, CallError> {
        self.call("Screens", &(), ANSWER_LIMIT).await
    }

    pub async fn displays(&self) -> Result<Vec<DisplayRow>, CallError> {
        self.call("Displays", &(), ANSWER_LIMIT).await
    }

    pub async fn faces(&self) -> Result<Vec<FaceRow>, CallError> {
        self.call("Faces", &(), ANSWER_LIMIT).await
    }

    pub async fn place_pointers(&self, rows: &[PlaceRow]) -> Result<(), CallError> {
        self.call("PlacePointers", &(rows,), ANSWER_LIMIT).await
    }

    pub async fn bluetooth_audio(&self) -> Result<Vec<String>, CallError> {
        self.call("BluetoothAudio", &(), ANSWER_LIMIT).await
    }

    pub async fn bluetooth_name(&self) -> Result<String, CallError> {
        self.call("BluetoothName", &(), ANSWER_LIMIT).await
    }

    pub async fn set_bluetooth_audio(&self, key: &str, on: bool) -> Result<bool, CallError> {
        self.call("SetBluetoothAudio", &(key, on), ANSWER_LIMIT)
            .await
    }

    pub async fn pair_bluetooth(&self, key: &str) -> Result<bool, CallError> {
        self.call("PairBluetooth", &(key,), ANSWER_LIMIT).await
    }

    pub async fn pointer_sharing(&self) -> Result<Vec<String>, CallError> {
        self.call("PointerSharing", &(), ANSWER_LIMIT).await
    }

    pub async fn set_pointer_sharing(&self, key: &str, on: bool) -> Result<(), CallError> {
        self.call("SetPointerSharing", &(key, on), ANSWER_LIMIT)
            .await
    }
}

pub async fn owner(connection: &Connection) -> Option<String> {
    name_owner::current(connection, NAME).await
}

pub enum Heard {
    Owner(Option<String>),
    Said { sender: String, said: Said },
}

pub enum Said {
    DevicesChanged,
    SoundChanged,
    TransferChanged(TransferRow),
    DeviceInfoChanged,
    CamerasChanged,
    PointersChanged,
    DisplaysChanged,
    FacesChanged,
    PairingRequest {
        name: String,
        model: String,
        screen: ScreenRow,
    },
    PairingEnded,
    PairingCodeChanged {
        code: String,
    },
    SetupChanged(SetupStatus),
    GroupStateChanged,
    PreferencesChanged,
    RingsChanged,
    Other,
}

pub struct Signals {
    owners: MessageStream,
    said: MessageStream,
}

impl Signals {
    pub async fn listen(connection: &Connection) -> zbus::Result<Signals> {
        let said = MatchRule::builder()
            .msg_type(MessageType::Signal)
            .interface(INTERFACE)?
            .path(PATH)
            .map(MatchRuleBuilder::build)?;
        Ok(Signals {
            owners: name_owner::stream(connection, Watched::Name(NAME), QUEUED_SIGNALS).await?,
            said: MessageStream::for_match_rule(said, connection, Some(QUEUED_SIGNALS)).await?,
        })
    }

    pub async fn next(&mut self) -> Option<Heard> {
        loop {
            let heard = tokio::select! {
                Some(message) = self.owners.next() => message.ok().and_then(|m| name_owner::changed(&m)).map(|change| Heard::Owner(change.owner())),
                Some(message) = self.said.next() => message.ok().map(|m| said(&m)),
                else => return None,
            };
            if let Some(heard) = heard {
                return Some(heard);
            }
        }
    }
}

fn said(message: &Message) -> Heard {
    let header = message.header();
    let sender = header.sender().map(ToString::to_string).unwrap_or_default();
    let said = match header.member().map(MemberName::as_str).unwrap_or_default() {
        "DevicesChanged" => Said::DevicesChanged,
        "SoundChanged" => Said::SoundChanged,
        "DeviceInfoChanged" => Said::DeviceInfoChanged,
        "CamerasChanged" => Said::CamerasChanged,
        "GroupStateChanged" => Said::GroupStateChanged,
        "PreferencesChanged" => Said::PreferencesChanged,
        "RingsChanged" => Said::RingsChanged,
        "PointersChanged" => Said::PointersChanged,
        "DisplaysChanged" => Said::DisplaysChanged,
        "FacesChanged" => Said::FacesChanged,
        "TransferChanged" => match message.body().deserialize::<TransferRow>() {
            Ok(row) => Said::TransferChanged(row),
            Err(_) => Said::Other,
        },
        "PairingEnded" => Said::PairingEnded,
        "PairingRequest" => pairing_request(message),
        "PairingCodeChanged" => match message.body().deserialize::<String>() {
            Ok(code) => Said::PairingCodeChanged { code },
            Err(_) => Said::Other,
        },
        "SetupChanged" => match message.body().deserialize::<SetupStatus>() {
            Ok(status) => Said::SetupChanged(status),
            Err(_) => Said::Other,
        },
        _ => Said::Other,
    };
    Heard::Said { sender, said }
}

fn pairing_request(message: &Message) -> Said {
    let body = message.body();
    if let Ok((name, _key, model, screen)) =
        body.deserialize::<(String, String, String, ScreenRow)>()
    {
        return Said::PairingRequest {
            name,
            model,
            screen,
        };
    }
    match body.deserialize::<(String, String)>() {
        Ok((name, _key)) => Said::PairingRequest {
            name,
            model: String::new(),
            screen: ScreenRow::default(),
        },
        Err(_) => Said::Other,
    }
}
