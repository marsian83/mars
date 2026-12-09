use super::super::cbrt;
use super::super::pod::Pod;
use super::super::pw::Model;

const PROP_MUTE: u32 = 0x1_0004;
const PROP_CHANNEL_VOLUMES: u32 = 0x1_0008;
const ROUTE_DEVICE: u32 = 3;
const ROUTE_PROPS: u32 = 10;

pub(crate) fn cubic(linear: f64) -> f64 {
    if linear <= 0.0 {
        0.0
    } else {
        cbrt::cbrt(linear)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Level {
    pub volume: f64,
    pub muted: bool,
}

fn level_in_props(props: &Pod) -> Option<Level> {
    let Some(Pod::Bool(muted)) = props.field(PROP_MUTE) else {
        return None;
    };
    let channels = props.field(PROP_CHANNEL_VOLUMES)?.floats()?;
    let first_channel = channels.first().copied().unwrap_or(0.0);
    Some(Level {
        volume: cubic(first_channel),
        muted: *muted,
    })
}

fn balance_in_props(props: &Pod) -> f64 {
    let Some(channels) = props.field(PROP_CHANNEL_VOLUMES).and_then(Pod::floats) else {
        return 0.0;
    };
    let [left, right] = channels.as_slice() else {
        return 0.0;
    };
    let (left, right) = (cubic(*left), cubic(*right));
    let louder = left.max(right);
    if louder <= 0.0 {
        return 0.0;
    }
    (right - left) / louder
}

fn volume_props(model: &Model, node: u32) -> Option<&Pod> {
    let n = model.nodes.get(&node)?;
    let dev = n
        .props
        .get("device.id")
        .and_then(|d| d.parse::<u32>().ok())
        .and_then(|d| model.devices.get(&d));
    let want = n
        .props
        .get("card.profile.device")
        .and_then(|d| d.parse::<i32>().ok());
    if let (Some(dev), Some(want)) = (dev, want) {
        let route_props = dev
            .routes
            .iter()
            .filter(|r| r.field(ROUTE_DEVICE).and_then(Pod::int) == Some(want))
            .filter_map(|r| r.field(ROUTE_PROPS))
            .find(|props| level_in_props(props).is_some());
        if route_props.is_some() {
            return route_props;
        }
    }
    n.params
        .iter()
        .find(|props| level_in_props(props).is_some())
}

pub(super) fn mixer_level(model: &Model, node: u32) -> Option<Level> {
    volume_props(model, node).and_then(level_in_props)
}

#[must_use]
pub(crate) fn balance(model: &Model, node: u32) -> f64 {
    volume_props(model, node).map_or(0.0, balance_in_props)
}
