use crate::modules::display::NightLightNow;

#[derive(Clone, Debug, Default)]
pub(crate) struct Wifi {
    pub off: bool,
    pub connected_to: Option<String>,
    pub networks: Vec<Network>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Network {
    pub path: String,
    pub name: String,
    pub connected: bool,
    pub joins: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Bluetooth {
    pub powered: bool,
    pub devices: Vec<Device>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Device {
    pub path: String,
    pub name: String,
    pub what: String,
    pub paired: bool,
    pub connected: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Sound {
    pub volume: f64,
    pub muted: bool,
    pub mic_muted: bool,
    pub default_sink: Option<String>,
    pub sinks: Vec<Sink>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Sink {
    pub id: String,
    pub name: String,
    pub label: String,
    pub icon: String,
    pub offered: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Vpn {
    pub up: bool,
    pub status: String,
    pub target: Option<String>,
    pub places: Vec<VpnPlace>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct VpnPlace {
    pub key: String,
    pub title: String,
    pub words: String,
    pub provider: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Power {
    pub current: String,
    pub choices: Vec<String>,
    pub on_ac: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Media {
    pub song: String,
    pub playing: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Chat {
    pub id: String,
    pub name: String,
    pub unread: i64,
}

pub(crate) trait Sources {
    fn wifi(&self) -> Option<Wifi> {
        None
    }
    fn bluetooth(&self) -> Option<Bluetooth> {
        None
    }
    fn sound(&self) -> Option<Sound> {
        None
    }
    #[expect(
        clippy::option_option,
        reason = "outer: whether there is a backlight at all; inner: whether its level could be read"
    )]
    fn backlight(&self) -> Option<Option<i64>> {
        None
    }
    fn night_light(&self) -> Option<NightLightNow> {
        None
    }
    fn vpn(&self) -> Option<Vpn> {
        None
    }
    fn power(&self) -> Option<Power> {
        None
    }
    fn hotspot(&self) -> Option<bool> {
        None
    }
    fn dnd(&self) -> Option<bool> {
        None
    }
    fn media(&self) -> Option<Media> {
        None
    }
    fn chats(&self) -> Vec<(String, Vec<Chat>)> {
        Vec::new()
    }
    fn setup_left(&self) -> Option<usize> {
        None
    }
}
