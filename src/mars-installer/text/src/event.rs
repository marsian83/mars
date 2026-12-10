use mars_install_proto::EngineMsg;

use crate::input::Key;
use crate::wifi::WifiNews;

pub(crate) enum Event {
    Key(Key),
    Resized,
    Engine(Box<EngineMsg>),
    EngineLost,
    Wifi(WifiNews),
}
