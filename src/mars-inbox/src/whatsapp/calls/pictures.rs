use std::sync::{Arc, Weak};

use anyhow::{Result, anyhow, bail};
use log::{info, warn};
use whatsapp_rust::voip::{CallHandle, KeyframeUrgency, VideoState, VideoUpgradeToken};

use super::state::changed;
use super::tell::tell_ours;
use crate::lock::lock;
use crate::screen::Screen;
use crate::whatsapp::Wa;
use crate::whatsapp::video::{Callbacks, OnGroup, Sink, Source, Video};

enum Picture {
    Camera,
    Screen(Screen),
    Off,
}

fn keyframe_asker(wa: Weak<Wa>) -> Box<dyn Fn() + Send> {
    Box::new(move || {
        let Some(wa) = wa.upgrade() else { return };
        if let Some(handle) = wa.calls.handle() {
            handle.request_peer_keyframe(KeyframeUrgency::Immediate);
        }
    })
}

fn their_picture_turned(wa: Weak<Wa>) -> Box<dyn Fn(u8) + Send> {
    Box::new(move |quarters| {
        let Some(wa) = wa.upgrade() else { return };
        if let Some(live) = lock(&wa.calls.live).as_mut() {
            live.info.turned = quarters;
            live.their_picture_came = true;
        }
        tokio::spawn(async move {
            their_picture(&wa).await;
            changed(&wa).await;
        });
    })
}

fn camera_noted(wa: Weak<Wa>) -> Arc<dyn Fn(&'static str) + Send + Sync> {
    Arc::new(move |note: &'static str| {
        let (Some(wa), Ok(runtime)) = (wa.upgrade(), tokio::runtime::Handle::try_current()) else {
            return;
        };
        runtime.spawn(async move {
            if note == "share-ended" {
                if let Err(e) = share_screen(&wa, false).await {
                    warn!("after the shared screen went: {e}");
                }
                return;
            }
            let news = match lock(&wa.calls.live).as_mut() {
                Some(live) if live.info.camera_note != note => {
                    live.info.camera_note = note.to_string();
                    true
                }
                _ => false,
            };
            if news {
                changed(&wa).await;
            }
        });
    })
}

fn flow_changed(wa: Weak<Wa>) -> Arc<dyn Fn() + Send + Sync> {
    Arc::new(move || {
        let (Some(wa), Ok(runtime)) = (wa.upgrade(), tokio::runtime::Handle::try_current()) else {
            return;
        };
        runtime.spawn(async move {
            if let Err(e) = tell_ours(&wa).await {
                warn!("telling them of our video: {e}");
            }
        });
    })
}

fn group_pictures_changed(wa: Weak<Wa>) -> OnGroup {
    Box::new(move |pictures| {
        let Some(wa) = wa.upgrade() else { return };
        if let Some(live) = lock(&wa.calls.live).as_mut() {
            live.info.pictures = pictures;
        }
        tokio::spawn(async move { changed(&wa).await });
    })
}

pub(super) fn new_video(wa: &Arc<Wa>) -> Arc<Video> {
    Video::new(
        wa.account.runtime_dir(),
        Callbacks {
            theirs_opened: keyframe_asker(Arc::downgrade(wa)),
            theirs: their_picture_turned(Arc::downgrade(wa)),
            note: camera_noted(Arc::downgrade(wa)),
            flow: flow_changed(Arc::downgrade(wa)),
            group: group_pictures_changed(Arc::downgrade(wa)),
        },
    )
}

pub(super) async fn their_picture(wa: &Arc<Wa>) {
    let handle = match lock(&wa.calls.live).as_ref() {
        Some(live) if live.their_picture_came => live.handle.clone(),
        _ => None,
    };
    if handle
        .and_then(|handle| handle.video_states())
        .is_some_and(|(_, theirs)| theirs == VideoState::Enabled)
    {
        set_their_video(wa, true).await;
    }
}

pub(super) async fn on_their_video(
    wa: &Arc<Wa>,
    handle: &CallHandle,
    state: VideoState,
    token: Option<VideoUpgradeToken>,
) {
    let id = handle.call_id().to_string();
    info!("call {id}: their video {state:?}");
    match state {
        VideoState::UpgradeRequest | VideoState::UpgradeRequestV2 => {
            let Some(token) = token else { return };
            let Some(pictures) = existing_or_new_video(wa) else {
                return;
            };
            if let Err(e) = handle
                .accept_video(token, Source(Arc::clone(&pictures)), Sink(pictures))
                .await
            {
                warn!("call {id}: taking their video: {e}");
            }
            set_their_video(wa, true).await;
        }
        VideoState::Enabled => {
            if existing_or_new_video(wa).is_some() {
                set_their_video(wa, true).await;
            }
        }
        state if state.is_inactive_for_call_mode() || state == VideoState::Paused => {
            set_their_video(wa, false).await;
        }
        _ => {}
    }
}

fn existing_or_new_video(wa: &Arc<Wa>) -> Option<Arc<Video>> {
    let mut slot = lock(&wa.calls.live);
    let live = slot.as_mut()?;
    if let Some(pictures) = live.video.clone() {
        return Some(pictures);
    }
    let pictures = new_video(wa);
    live.set_video(Arc::clone(&pictures));
    Some(pictures)
}

async fn set_their_video(wa: &Arc<Wa>, on: bool) {
    let moved = match lock(&wa.calls.live).as_mut() {
        Some(live) if live.info.their_video != on => {
            live.info.their_video = on;
            live.info.video |= on;
            true
        }
        _ => false,
    };
    if moved {
        changed(wa).await;
    }
}

pub(in crate::whatsapp) async fn camera(wa: &Arc<Wa>, on: bool) -> Result<()> {
    picture(wa, if on { Picture::Camera } else { Picture::Off }).await
}

pub(in crate::whatsapp) async fn share_screen(wa: &Arc<Wa>, on: bool) -> Result<()> {
    wa.calls.handle_or_err()?;
    if on {
        return start_sharing(wa).await;
    }
    let (sharing, back) = match lock(&wa.calls.live).as_ref() {
        Some(live) => (
            live.video.as_ref().is_some_and(|v| v.sharing()),
            live.camera_before_share,
        ),
        None => return Ok(()),
    };
    if !sharing {
        return Ok(());
    }
    if back && picture(wa, Picture::Camera).await.is_ok() {
        return Ok(());
    }
    picture(wa, Picture::Off).await
}

async fn start_sharing(wa: &Arc<Wa>) -> Result<()> {
    let Some(screen) = Screen::pick().await? else {
        info!("no screen chosen to share");
        return Ok(());
    };
    info!("sharing a screen (PipeWire node {})", screen.node);
    let camera_was = lock(&wa.calls.live)
        .as_ref()
        .and_then(|live| live.video.clone())
        .is_some_and(|v| v.camera());
    picture(wa, Picture::Screen(screen)).await?;
    if let Some(live) = lock(&wa.calls.live).as_mut() {
        live.camera_before_share = camera_was;
    }
    Ok(())
}

async fn picture(wa: &Arc<Wa>, want: Picture) -> Result<()> {
    wa.calls.handle_or_err()?;
    match want {
        Picture::Off => {
            let had = lock(&wa.calls.live)
                .as_ref()
                .and_then(|live| live.video.clone());
            if let Some(pictures) = had {
                pictures.camera_off();
            }
        }
        Picture::Screen(screen) => {
            let pictures = existing_or_new_video(wa).ok_or_else(|| anyhow!("the call is over"))?;
            if !pictures.share(screen) {
                bail!("the screen can't be shared");
            }
        }
        Picture::Camera => existing_or_new_video(wa)
            .ok_or_else(|| anyhow!("the call is over"))?
            .camera_on(),
    }
    let told = tell_ours(wa).await;
    if let Some(live) = lock(&wa.calls.live).as_mut() {
        live.info.camera = live.video.as_ref().is_some_and(|v| v.camera());
        live.info.sharing = live.video.as_ref().is_some_and(|v| v.sharing());
    }
    changed(wa).await;
    told
}
