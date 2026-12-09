use tokio::sync::mpsc;
use tokio::sync::watch;

use crate::module::Ctx;
use follower::Follower;

mod calls;
mod follower;
mod model;

pub(super) use calls::pair_bluetooth;
pub(super) use calls::set_bluetooth_audio;
pub(super) use calls::set_display;
pub(super) use calls::set_pointer_sharing;
pub(super) use model::Bluetooth;
pub(super) use model::Display;
pub(in crate::modules) use model::DisplayRow;
pub(super) use model::Edges;
pub(super) use model::Face;
pub(in crate::modules) use model::FaceRow;
pub(super) use model::Fold;
pub(super) use model::KnownScreen;
pub(super) use model::Physical;
pub(in crate::modules) use model::PlaceRow;
pub(super) use model::PlaceRows;
pub(super) use model::Pointer;
pub(in crate::modules) use model::PointerRow;
pub(super) use model::Route;
pub(super) use model::Seen;
pub(super) use model::Shape;

#[must_use]
pub(super) fn follow(ctx: &Ctx) -> (mpsc::UnboundedReceiver<Seen>, PlaceRows) {
    let (seen, seen_here) = mpsc::unbounded_channel();
    let (places, places_there) = watch::channel(None);
    let follower = Follower {
        seen,
        places: places_there,
        may_place: ctx.acting().is_ok(),
    };
    ctx.spawn(async move {
        if let Err(error) = follower.followed().await {
            log::debug!("arrangement: following mars-link: {error}");
        }
    });
    (seen_here, places)
}
