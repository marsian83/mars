use crate::clock::unix_now;
use std::sync::Arc;

use anyhow::{Result, anyhow, bail};
use log::{info, warn};
use whatsapp_rust::types::call::IncomingCall;
use whatsapp_rust::voip::CallHandle;
use whatsapp_rust::{Client, Jid};

use super::finish::{End, close_note, finish};
use super::pictures::{new_video, their_picture};
use super::state::{Live, changed};
use super::watch::watch;
use crate::audio::{self, EchoCancel};
use crate::bus::Call;
use crate::lock::lock;
use crate::whatsapp::video::{Sink, Source, Video};
use crate::whatsapp::{Wa, is_group, media};

type Microphone = async_channel::Receiver<Vec<i16>>;
type Speaker = async_channel::Sender<Vec<i16>>;

fn open_audio(echo: Option<&EchoCancel>) -> Result<(Microphone, Speaker)> {
    Ok((
        audio::microphone(echo.map(|echo| echo.microphone.as_str()))?,
        audio::speaker(echo.map(|echo| echo.speaker.as_str()))?,
    ))
}

fn take_offer(wa: &Wa) -> Result<IncomingCall> {
    let mut slot = lock(&wa.calls.live);
    let live = slot.as_mut().ok_or_else(|| anyhow!("no call is ringing"))?;
    live.ring = None;
    live.offer
        .take()
        .ok_or_else(|| anyhow!("that call is answered already"))
}

async fn accept_offer(
    client: &Client,
    offer: &IncomingCall,
    echo: Option<&EchoCancel>,
    pictures: Option<&Arc<Video>>,
) -> Result<CallHandle> {
    let (mic, speaker) = open_audio(echo)?;
    let voip = client.voip();
    let accepting = if offer.group.is_some() {
        voip.accept(offer).audio(mic, speaker)
    } else {
        voip.accept(offer).audio_opus(mic, speaker)
    };
    let accepting = match pictures {
        Some(pictures) => {
            pictures.camera_on();
            accepting.video(Source(Arc::clone(pictures)), Sink(Arc::clone(pictures)))
        }
        None => accepting,
    };
    accepting.start().await.map_err(|e| anyhow!("{e}"))
}

fn attach_handle(
    wa: &Wa,
    id: &str,
    handle: &CallHandle,
    echo: Option<EchoCancel>,
    pictures: Option<Arc<Video>>,
) -> Option<u32> {
    let mut slot = lock(&wa.calls.live);
    if let Some(live) = slot.as_mut().filter(|live| live.info.id == id) {
        live.handle = Some(handle.clone());
        live.echo = echo;
        if let Some(pictures) = pictures {
            live.set_video(pictures);
        }
        live.info.state = "connecting".to_string();
        Some(std::mem::take(&mut live.note))
    } else {
        if let Some(pictures) = &pictures {
            pictures.close();
        }
        None
    }
}

pub(in crate::whatsapp) async fn answer(wa: &Arc<Wa>) -> Result<()> {
    let offer = take_offer(wa)?;
    let id = offer.action.call_id().to_string();
    let client = wa.client()?;
    let echo = EchoCancel::start(&wa.account.id);
    let wanted_video = lock(&wa.calls.live)
        .as_ref()
        .is_some_and(|live| live.info.video);
    let pictures = wanted_video.then(|| new_video(wa));
    let handle = match accept_offer(client, &offer, echo.as_ref(), pictures.as_ref()).await {
        Ok(handle) => handle,
        Err(e) => {
            if let Some(pictures) = &pictures {
                pictures.close();
            }
            client.voip().reject(&offer).await.ok();
            finish(wa, &id, End::Missed).await;
            return Err(e);
        }
    };
    let Some(note) = attach_handle(wa, &id, &handle, echo, pictures) else {
        info!(
            "call {id}: hung up while answering ({:?})",
            handle.terminate().await
        );
        return Ok(());
    };
    close_note(note).await;
    changed(wa).await;
    their_picture(wa).await;
    watch(Arc::clone(wa), handle);
    Ok(())
}

async fn place_group(
    client: &Client,
    peer: &Jid,
    devices: (Microphone, Speaker),
    pictures: Option<&Arc<Video>>,
) -> Result<CallHandle> {
    let voip = client.voip();
    let placed = voip.group_call_by_id(peer).audio(devices.0, devices.1);
    let placed = match pictures {
        Some(pictures) => {
            pictures.camera_on();
            placed
                .video(Source(Arc::clone(pictures)), Sink(Arc::clone(pictures)))
                .start()
                .await
        }
        None => placed.start().await,
    };
    placed.map_err(|e| anyhow!("{e}"))
}

async fn place_direct(
    client: &Client,
    peer: &Jid,
    devices: (Microphone, Speaker),
    pictures: Option<&Arc<Video>>,
) -> Result<CallHandle> {
    let voip = client.voip();
    let placed = voip.call(peer).audio_opus(devices.0, devices.1);
    let placed = match pictures {
        Some(pictures) => {
            pictures.camera_on();
            placed
                .video(Source(Arc::clone(pictures)), Sink(Arc::clone(pictures)))
                .start()
                .await
        }
        None => placed.start().await,
    };
    placed.map_err(|e| anyhow!("{e}"))
}

fn name_of_chat(wa: &Wa, chat: &str, group: bool) -> String {
    if group {
        wa.store
            .group_name(chat)
            .unwrap_or_else(|| "Group call".to_string())
    } else {
        wa.store.name_of(chat, "", false)
    }
}

pub(in crate::whatsapp) async fn start(wa: &Arc<Wa>, chat: &str, with_video: bool) -> Result<()> {
    let group = is_group(chat);
    let client = wa.client()?;
    let peer: Jid = chat
        .parse()
        .map_err(|e| anyhow!("bad chat id {chat}: {e}"))?;
    if lock(&wa.calls.live).is_some() {
        bail!("already on a call");
    }
    let name = name_of_chat(wa, chat, group);
    let echo = EchoCancel::start(&wa.account.id);
    let devices = open_audio(echo.as_ref())?;
    let pictures = with_video.then(|| new_video(wa));
    let placed = if group {
        place_group(client, &peer, devices, pictures.as_ref()).await
    } else {
        place_direct(client, &peer, devices, pictures.as_ref()).await
    };
    let handle = match placed {
        Ok(handle) => handle,
        Err(e) => {
            if let Some(pictures) = &pictures {
                pictures.close();
            }
            return Err(e);
        }
    };
    let info = Call {
        id: handle.call_id().to_string(),
        chat: chat.to_string(),
        name,
        picture: media::cached_picture(&wa.pictures, chat),
        state: "calling".to_string(),
        incoming: false,
        video: with_video,
        muted: false,
        since: unix_now(),
        group,
        ..Call::default()
    };
    info!("call {}: calling", info.id);
    let ring = audio::ringback(echo.as_ref().map(|echo| echo.speaker.as_str()))
        .map_err(|e| warn!("can't play the ringback: {e}"))
        .ok();
    *lock(&wa.calls.live) = Some(Live::new(info, None, Some(handle.clone()), ring, echo));
    if let Some(pictures) = pictures
        && let Some(live) = lock(&wa.calls.live).as_mut()
    {
        live.set_video(pictures);
    }
    changed(wa).await;
    watch(Arc::clone(wa), handle);
    Ok(())
}

pub(in crate::whatsapp) async fn hang_up(wa: &Arc<Wa>) -> Result<()> {
    let (id, offer, handle) = {
        let mut slot = lock(&wa.calls.live);
        let live = slot.as_mut().ok_or_else(|| anyhow!("no call"))?;
        live.ring = None;
        (live.info.id.clone(), live.offer.take(), live.handle.clone())
    };
    if let Some(handle) = handle {
        info!("call {id}: hanging up ({:?})", handle.terminate().await);
        finish(wa, &id, End::Over).await;
    } else {
        if let Some(offer) = offer
            && let Ok(client) = wa.client()
        {
            client.voip().reject(&offer).await.ok();
        }
        finish(wa, &id, End::Declined).await;
    }
    Ok(())
}

pub(in crate::whatsapp) async fn mute(wa: &Arc<Wa>, muted: bool) -> Result<()> {
    let handle = wa.calls.handle().ok_or_else(|| anyhow!("no call"))?;
    handle.set_muted(muted).await.map_err(|e| anyhow!("{e}"))?;
    if let Some(live) = lock(&wa.calls.live).as_mut() {
        live.info.muted = muted;
    }
    changed(wa).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn hanging_up_while_the_call_is_being_answered_ends_it() {
        let (wa, dir) = Wa::for_tests("hang-up");
        let info = Call {
            id: "c1".to_string(),
            chat: "111@lid".to_string(),
            state: "ringing".to_string(),
            incoming: true,
            ..Call::default()
        };
        *lock(&wa.calls.live) = Some(Live::new(info, None, None, None, None));
        hang_up(&wa).await.unwrap();
        assert!(!wa.calls.is("c1"));
        let line = wa.store.message("111@lid", "call-c1").unwrap().unwrap();
        assert_eq!(line.text, "Declined voice call");
        std::fs::remove_dir_all(dir).ok();
    }
}
