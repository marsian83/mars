use std::fmt::Display;
use std::sync::Arc;

use anyhow::{Result, bail};
use log::info;
use whatsapp_rust::voip::VideoState;

use super::state::{Live, changed};
use crate::lock::lock;
use crate::whatsapp::Wa;
use crate::whatsapp::video::{Sink, Source, Video};

#[derive(Debug, PartialEq, Eq)]
enum Tell {
    Nothing,
    Start,
    Resume,
    Stop,
}

fn to_tell(ours: VideoState, theirs: VideoState, flowing: bool, none_wanted: bool) -> Tell {
    let sending = !ours.is_inactive_for_call_mode();
    if flowing && !sending {
        if theirs.is_upgrade_request() {
            Tell::Nothing
        } else if ours == VideoState::Stopped || !theirs.is_inactive_for_call_mode() {
            Tell::Resume
        } else {
            Tell::Start
        }
    } else if !flowing && none_wanted && ours == VideoState::Enabled {
        Tell::Stop
    } else {
        Tell::Nothing
    }
}

pub(super) async fn tell_ours(wa: &Arc<Wa>) -> Result<()> {
    let _one = wa.calls.telling.lock().await;
    let (handle, pictures) = {
        let live = lock(&wa.calls.live);
        match live.as_ref() {
            Some(Live {
                handle: Some(handle),
                video: Some(pictures),
                info,
                ..
            }) if info.state == "active" => (handle.clone(), Arc::clone(pictures)),
            _ => return Ok(()),
        }
    };
    let Some((ours, theirs)) = handle.video_states() else {
        return Ok(());
    };
    let flowing = pictures.flowing();
    let none_wanted = pictures.blocked() || (!pictures.camera() && !pictures.sharing());
    let tell = to_tell(ours, theirs, flowing, none_wanted);
    if tell == Tell::Nothing {
        return Ok(());
    }
    let id = handle.call_id().to_string();
    info!("call {id}: our video: {tell:?} (ours {ours:?}, theirs {theirs:?})");
    let (source, sink) = (Source(Arc::clone(&pictures)), Sink(Arc::clone(&pictures)));
    let told = match tell {
        Tell::Start => handle.start_video(source, sink).await,
        Tell::Resume => handle.resume_video(source, sink).await,
        Tell::Stop => handle.stop_video().await,
        Tell::Nothing => Ok(()),
    };
    after_telling(wa, &pictures, &tell, told).await
}

async fn after_telling<E: Display>(
    wa: &Arc<Wa>,
    pictures: &Video,
    tell: &Tell,
    told: Result<(), E>,
) -> Result<()> {
    match told {
        Ok(()) => {
            if *tell != Tell::Stop
                && let Some(live) = lock(&wa.calls.live).as_mut()
            {
                live.info.video = true;
            }
            Ok(())
        }
        Err(e) if *tell == Tell::Stop => bail!("telling them our camera went off: {e}"),
        Err(e) => {
            pictures.camera_off();
            if let Some(live) = lock(&wa.calls.live).as_mut() {
                live.info.camera = false;
                live.info.sharing = false;
            }
            changed(wa).await;
            bail!("{e}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use VideoState::{Disabled, Enabled, Stopped, UpgradeRequestV2};

    #[test]
    fn a_voice_call_whose_camera_comes_on_later_becomes_a_video_call() {
        assert_eq!(to_tell(Disabled, Disabled, true, false), Tell::Start);
        assert_eq!(to_tell(Disabled, Disabled, false, true), Tell::Nothing);
    }

    #[test]
    fn our_direction_is_taken_up_again_when_theirs_is_on_or_ours_was_stopped() {
        assert_eq!(to_tell(Disabled, Enabled, true, false), Tell::Resume);
        assert_eq!(to_tell(Stopped, Enabled, true, false), Tell::Resume);
        assert_eq!(to_tell(Stopped, Stopped, true, false), Tell::Resume);
    }

    #[test]
    fn a_video_call_with_the_camera_switched_off_tells_them_it_is_off() {
        assert_eq!(to_tell(Enabled, Enabled, false, true), Tell::Stop);
    }

    #[test]
    fn a_camera_still_starting_or_a_pipeline_started_again_tells_nothing() {
        assert_eq!(to_tell(Enabled, Enabled, false, false), Tell::Nothing);
        assert_eq!(to_tell(Enabled, Enabled, true, false), Tell::Nothing);
        assert_eq!(to_tell(Stopped, Enabled, false, true), Tell::Nothing);
    }

    #[test]
    fn an_upgrade_request_under_way_either_way_tells_nothing() {
        assert_eq!(
            to_tell(UpgradeRequestV2, Disabled, true, false),
            Tell::Nothing
        );
        assert_eq!(
            to_tell(Disabled, UpgradeRequestV2, true, false),
            Tell::Nothing
        );
    }
}
